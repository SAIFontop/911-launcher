import { create } from "zustand";
import { toast } from "@/design";
import { data, type LaunchHandle } from "@/lib/data";
import { displayName } from "@/lib/format";
import { playSound } from "@/lib/sound";
import type { PreflightEvent } from "@/lib/models";
import { usePrefs } from "@/app/store";
import { i18n } from "@/i18n";
import { initialPreflight, preflightReducer, type PreflightAction, type PreflightState } from "./preflight";

interface PlaySession {
  state: PreflightState;
  serverKey: string | null;
  serverName: string | null;
  handle: LaunchHandle | null;
  play(req: { serverKey: string; serverName: string; profileId: string | null }): void;
  /**
   * The servers' auto-queue found a slot and started the join itself (integration #9): the PLAY
   * button and the preflight progress follow that run as if PLAY had been pressed here.
   */
  adopt(serverKey: string, since: number): void;
  /** Stops the launch; refused (toast) once FiveM is already starting. */
  cancel(): Promise<void>;
  /** Join from the already running game (after the `confirm` event). */
  confirmRunning(): void;
  /** Mock only: pretend the game closed. */
  simulateExit(): void;
}

/**
 * Lives outside the Play page so a launch keeps going while the user
 * browses other sections.
 */
export const usePlaySession = create<PlaySession>()((set, get) => {
  const dispatch = (action: PreflightAction) => set((s) => ({ state: preflightReducer(s.state, action) }));

  const onEvent = (event: PreflightEvent) => {
    dispatch({ type: "event", event, at: Date.now() });
    const name = get().serverName ?? "";
    if (event.type === "game-started") {
      playSound("started");
      toast({ tone: "ok", title: i18n.t("toast.launched", { server: name }), description: i18n.t("toast.launchedLine") });
    } else if (event.type === "failed") {
      playSound("failed");
      const why = event.reason.startsWith("errors.") ? i18n.t(event.reason, { defaultValue: i18n.t("errors.unknown") }) : null;
      toast({
        tone: "danger",
        title: i18n.t("toast.failed"),
        description: why ? `${i18n.t(`preflight.step.${event.step}`)} · ${why}` : i18n.t(`preflight.step.${event.step}`),
      });
      set({ handle: null });
    } else if (event.type === "game-exited") {
      toast({ tone: "info", title: i18n.t("toast.exited"), description: i18n.t("toast.exitedLine") });
      set({ handle: null });
    }
  };

  return {
    state: initialPreflight(),
    serverKey: null,
    serverName: null,
    handle: null,

    play({ serverKey, serverName, profileId }) {
      if (get().state.phase !== "ready") return;
      dispatch({ type: "start", at: Date.now() });
      playSound("launch");
      set({ serverKey, serverName });
      const handle = data.launcher.play({ server_key: serverKey, profile_id: profileId }, onEvent);
      set({ handle });
    },

    adopt(serverKey, since) {
      if (get().state.phase !== "ready" || !data.launcher.adopt) return;
      dispatch({ type: "start", at: Date.now() });
      set({ serverKey, serverName: null });
      // Play shows the run on the queued server.
      usePrefs.getState().selectServer(serverKey);
      void data.servers.get(serverKey).then((s) => {
        if (s && get().serverKey === serverKey) set({ serverName: displayName(s.server) });
      });
      const handle = data.launcher.adopt({ server_key: serverKey, profile_id: null }, onEvent, since);
      set({ handle });
    },

    async cancel() {
      const handle = get().handle;
      const ok = (await handle?.cancel()) ?? true;
      if (ok === false) {
        toast({ tone: "info", title: i18n.t("toast.cancelTooLate") });
        return;
      }
      if (get().handle !== handle) return; // a new launch started meanwhile
      dispatch({ type: "cancel" });
      set({ handle: null });
    },

    confirmRunning() {
      const { handle, state } = get();
      if (!handle?.confirm || !state.confirm) return;
      dispatch({ type: "confirmed" });
      handle.confirm();
    },

    simulateExit() {
      get().handle?.simulateExit?.();
    },
  };
});

// Inside the desktop app: follow joins the servers' auto-queue starts.
data.launcher.onAutoJoin?.((serverKey, at) => usePlaySession.getState().adopt(serverKey, at));

// Dev builds only: lets the real-app driver (tools/real-run.mjs) read the very store the app uses.
if (import.meta.env.DEV) (window as unknown as { __l911PlaySession?: typeof usePlaySession }).__l911PlaySession = usePlaySession;
