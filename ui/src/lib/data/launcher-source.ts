import { listen } from "@tauri-apps/api/event";
import {
  commands as core,
  L911_EVENT,
  PREFLIGHT_EVENT,
  type CoreEvent,
  type PreflightReport,
  type PreflightStepEvent,
} from "../ipc/core.gen";
import { asIpcError } from "../ipc/backend";
import type { PreflightEvent, PreflightRequest, PreflightStepId } from "../models";
import { commands as servers, type QueueStatus } from "../../features/servers/ipc.gen";
import type { DataSource, LaunchHandle } from "./source";
import { StepAggregator, uiStepFor } from "./preflight-map";

/** How often the "in game" state re-checks that FiveM still runs (GameExited also triggers a check). */
const RUNNING_POLL_MS = 3_000;
/** Emitted by `crates/l911-servers/src/service.rs` (`EV_QUEUE`). */
const QUEUE_EVENT = "servers://queue";
/** Preflight steps kept for a run adopted a moment after it started (auto-queue). */
const RECENT_STEPS = 64;

type Sub<T> = Set<(v: T) => void>;

/**
 * One listener per backend event for the whole app, registered when the source is created. Runs
 * subscribe synchronously, so a run never misses steps emitted while its own listener would still
 * be registering, and a run adopted after it started can replay the steps it missed.
 */
function createBus() {
  const steps: Sub<PreflightStepEvent> = new Set();
  const events: Sub<CoreEvent> = new Set();
  const queue: Sub<QueueStatus> = new Set();
  const recent: { payload: PreflightStepEvent; at: number }[] = [];
  const fan = <T>(subs: Sub<T>, v: T) => {
    for (const f of [...subs]) f(v);
  };
  const ready = Promise.all([
    listen<PreflightStepEvent>(PREFLIGHT_EVENT, ({ payload }) => {
      recent.push({ payload, at: Date.now() });
      if (recent.length > RECENT_STEPS) recent.shift();
      fan(steps, payload);
    }),
    listen<CoreEvent>(L911_EVENT, ({ payload }) => fan(events, payload)),
    listen<QueueStatus>(QUEUE_EVENT, ({ payload }) => payload && fan(queue, payload)),
  ]).then(() => undefined);
  const on = <T>(subs: Sub<T>, f: (v: T) => void) => {
    subs.add(f);
    return () => void subs.delete(f);
  };
  return {
    ready,
    onStep: (f: (p: PreflightStepEvent) => void) => on(steps, f),
    onEvent: (f: (e: CoreEvent) => void) => on(events, f),
    onQueue: (f: (q: QueueStatus) => void) => on(queue, f),
    /** Steps received at or after `since` (Date.now() ms). */
    stepsSince: (since: number) => recent.filter((r) => r.at >= since).map((r) => r.payload),
  };
}

type Bus = ReturnType<typeof createBus>;

/**
 * - `join`: PLAY pressed here; we call `plugin:l911-servers|join` ourselves.
 * - `adopt`: the servers' auto-queue found a slot and called `join` itself (it emits
 *   `servers://queue` `joining` right before, then `joined`/`failed` when `join` returns). The run
 *   follows that preflight from the first step emitted after `since`.
 */
type Mode = { kind: "join" } | { kind: "adopt"; since: number };

function startRun(bus: Bus, req: PreflightRequest, onEvent: (e: PreflightEvent) => void, mode: Mode): LaunchHandle {
  let closed = false;
  let session: string | null = null;
  let awaitingSession = false;
  /** A `join` request is running in core (only then can core cancel anything). */
  let inFlight = false;
  let agg = new StepAggregator();
  let orders = new Map<string, number>();
  let inGame = false;
  let launchStarted = false;
  let lastFailed: PreflightStepId | null = null;
  /** Adopt mode: live steps wait until the missed ones are replayed (keeps their order). */
  let holdLive = false;
  let poll: ReturnType<typeof setInterval> | null = null;
  const subs: (() => void)[] = [];

  const emit = (e: PreflightEvent) => {
    if (!closed) onEvent(e);
  };
  const close = () => {
    if (closed) return;
    closed = true;
    if (poll) clearInterval(poll);
    for (const u of subs) u();
  };

  const checkStillRunning = async () => {
    try {
      const st = await core.coreGameStatus();
      if (!st.running && inGame) {
        emit({ type: "game-exited" });
        close();
      }
    } catch {
      /* transient: next tick */
    }
  };
  const enterGame = () => {
    if (inGame || closed) return;
    inGame = true;
    emit({ type: "game-started" });
    poll = setInterval(() => void checkStillRunning(), RUNNING_POLL_MS);
  };

  const onStep = (payload: PreflightStepEvent, replay = false) => {
    if (closed || (holdLive && !replay)) return;
    // One run at a time in core (`core.preflight_busy`): the first step after our request is ours.
    if (session === null && awaitingSession) session = payload.session_id;
    if (payload.session_id !== session) return;
    if (payload.step === "core.launch" && payload.status === "running") launchStarted = true;
    for (const u of agg.push(payload.step, payload.status)) {
      if (u.status === "failed") lastFailed = u.step;
      emit({ type: "step", step: u.step, status: u.status });
    }
  };
  subs.push(bus.onStep((p) => onStep(p)));
  subs.push(
    bus.onEvent((payload) => {
      if (closed) return;
      if (payload.type === "GameStarted" && launchStarted) enterGame();
      else if (payload.type === "GameExited" && inGame) void checkStillRunning();
    }),
  );

  const loadOrders = async () => {
    try {
      const st = await core.coreStatus();
      orders = new Map(st.preflight_steps.map((s) => [s.id, s.order]));
    } catch {
      orders = new Map();
    }
    agg = new StepAggregator(orders);
  };

  const failedStep = (r: PreflightReport): PreflightStepId => {
    const f = r.steps.find((s) => s.status === "failed");
    return f ? uiStepFor(f.step, orders.get(f.step)) : "game";
  };

  /** The run ended well: FiveM is up, or the user joined a running game. */
  const succeeded = async () => {
    for (const u of agg.finish()) emit({ type: "step", step: u.step, status: u.status });
    // GameStarted may have come already; otherwise FiveM is up (or the user joined a running game).
    if (!inGame) {
      try {
        const st = await core.coreGameStatus();
        if (st.running) enterGame();
        else {
          emit({
            type: "failed",
            step: "monitor",
            reason: "errors.core.game_not_started",
          });
          close();
        }
      } catch {
        enterGame();
      }
    }
  };

  /** A refused or failed run, by error code. A cancel (asked through this handle) ends quietly. */
  const ended = (code: string | undefined, messageKey: string | undefined, step: PreflightStepId, allowRunning: boolean) => {
    if (code === "core.game_running" && !allowRunning) {
      emit({ type: "confirm", reason: "game_running" });
      return;
    }
    if (code !== "core.preflight_cancelled") emit({ type: "failed", step, reason: messageKey ?? "errors.core.other" });
    close();
  };

  const run = async (allowRunning: boolean) => {
    session = null;
    launchStarted = false;
    await loadOrders();
    // The bus must be live before core emits the first step.
    await bus.ready;
    if (closed) return;
    awaitingSession = true;
    inFlight = true;
    let report: PreflightReport;
    try {
      report = await servers.join(req.server_key, allowRunning);
    } catch (e) {
      const err = asIpcError(e);
      emit({
        type: "failed",
        step: err.code.startsWith("servers.") ? "server" : "game",
        reason: err.message_key,
      });
      close();
      return;
    } finally {
      awaitingSession = false;
      inFlight = false;
    }
    if (closed) return;
    if (!report.ok) {
      ended(report.error?.code, report.error?.message_key, failedStep(report), allowRunning);
      return;
    }
    await succeeded();
  };

  const adopt = async (since: number) => {
    awaitingSession = true;
    inFlight = true;
    holdLive = true;
    let pending: QueueStatus | null = null;
    const onQueue = (q: QueueStatus) => {
      if (closed || q.key !== req.server_key) return;
      if (holdLive) {
        pending = q; // handled once the missed steps are replayed
        return;
      }
      if (q.state === "joined") {
        inFlight = false;
        void succeeded();
      } else if (q.state === "failed" || q.state === "cancelled" || q.state === "timed_out") {
        inFlight = false;
        const code = q.detail ?? undefined;
        ended(code, code ? `errors.${code}` : undefined, lastFailed ?? "game", false);
      }
    };
    subs.push(bus.onQueue(onQueue));
    await loadOrders();
    // Every step since the queue said `joining` (buffered by the bus, also while we waited), then live.
    for (const p of bus.stepsSince(since)) onStep(p, true);
    holdLive = false;
    if (pending) onQueue(pending);
  };

  if (mode.kind === "join") void run(false);
  else void adopt(mode.since);

  return {
    async cancel() {
      if (closed) return true;
      if (inGame || launchStarted) return false;
      if (!inFlight) {
        // Waiting for the user's confirmation, or not started yet: nothing runs in core.
        close();
        return true;
      }
      const attempt = async () => {
        try {
          return await core.corePreflightCancel(session);
        } catch {
          return false;
        }
      };
      let ok = await attempt();
      if (!ok && !launchStarted && !closed && inFlight) {
        // The request may not have reached core's pipeline yet: try once more.
        await new Promise((r) => setTimeout(r, 250));
        ok = !launchStarted && (await attempt());
      }
      if (ok) close();
      return ok;
    },
    confirm() {
      if (!closed) void run(true);
    },
  };
}

/**
 * Real PLAY (SYSTEM.md 1.4/1.5): `plugin:l911-servers|join` runs core's preflight for the server's
 * join target. Progress comes from `preflight://step`, the game state from `l911://event`
 * (`GameStarted` / `GameExited`) plus a light `core_game_status` poll while in game.
 *
 * - `core.game_running` (FiveM already open) → emits `confirm`; `handle.confirm()` re-runs with
 *   `allowRunning = true` (steps that write game files are skipped by core).
 * - Cancel → `core_preflight_cancel`: core rolls back every temporary change; refused (resolves
 *   `false`) once the launch step started.
 * - Auto-queue (integration #9): `onAutoJoin` reports a join the servers' queue started; `adopt`
 *   follows it like a PLAY pressed here.
 */
export function createLauncherSource(): DataSource["launcher"] {
  const bus = createBus();
  return {
    play: (req, onEvent) => startRun(bus, req, onEvent, { kind: "join" }),
    adopt: (req, onEvent, since) => startRun(bus, req, onEvent, { kind: "adopt", since }),
    onAutoJoin(cb) {
      return bus.onQueue((q) => {
        if (q.state === "joining") cb(q.key, Date.now());
      });
    },
  };
}
