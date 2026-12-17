import type {
  AppNotification,
  Favorite,
  PreflightEvent,
  PreflightRequest,
  Profile,
  ReadinessItem,
  ServerSummary,
} from "../models";

/** A running preflight + game session. */
export interface LaunchHandle {
  /**
   * Stops the launch. Resolves `false` when it is too late (FiveM is already starting): the launch
   * then goes on and the caller must keep showing it. The mock cancels synchronously.
   */
  cancel(): Promise<boolean> | void;
  /** After a `confirm` event: join from the running game. */
  confirm?: () => void;
  /** Only the mock source can fake a game exit; the real one listens for GameExited. */
  simulateExit?: () => void;
}

/**
 * Everything the screens read or trigger. Screens only talk to this
 * interface (through the hooks in ./index.ts). Each part is real inside the desktop app
 * and falls back to the mock in the plain Vite preview and in tests.
 */
export interface DataSource {
  servers: {
    list(): Promise<ServerSummary[]>;
    get(key: string): Promise<ServerSummary | null>;
    favorites(): Promise<Favorite[]>;
    /** Latency in ms (the live measurement while connected to it, else a TCP ping); `null` = unreachable/unknown. */
    ping(key: string): Promise<number | null>;
  };
  profiles: {
    list(): Promise<Profile[]>;
  };
  readiness: {
    check(serverKey: string, profileId: string | null): Promise<ReadinessItem[]>;
  };
  notifications: {
    list(): Promise<AppNotification[]>;
    markAllRead(): Promise<void>;
  };
  launcher: {
    /** Runs SYSTEM.md 1.5 and keeps emitting until the game exits. */
    play(req: PreflightRequest, onEvent: (e: PreflightEvent) => void): LaunchHandle;
    /**
     * Desktop app only: follows a run someone else started (the servers' auto-queue), from the
     * first preflight step at or after `since` (Date.now() ms).
     */
    adopt?(req: PreflightRequest, onEvent: (e: PreflightEvent) => void, since: number): LaunchHandle;
    /** Desktop app only: the auto-queue started a join for `serverKey` at `at`. Returns unsubscribe. */
    onAutoJoin?(cb: (serverKey: string, at: number) => void): () => void;
  };
}
