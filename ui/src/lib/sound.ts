import { usePrefs, type SoundEvent } from "@/app/store";

/**
 * Launcher cues, synthesised with Web Audio: no sound files ship with the app.
 * Each cue is a list of notes `[frequency Hz, start s, length s, wave]`.
 */
type Note = [number, number, number, OscillatorType];

const CUES: Record<SoundEvent, { notes: Note[]; gain: number }> = {
  // Two-tone light bar chirp: PLAY was pressed.
  launch: {
    gain: 0.18,
    notes: [
      [660, 0, 0.09, "triangle"],
      [880, 0.1, 0.09, "triangle"],
      [660, 0.2, 0.09, "triangle"],
      [988, 0.3, 0.16, "triangle"],
    ],
  },
  // Rising major triad: the game is up.
  started: {
    gain: 0.2,
    notes: [
      [523.25, 0, 0.14, "sine"],
      [659.25, 0.09, 0.14, "sine"],
      [783.99, 0.18, 0.32, "sine"],
      [1046.5, 0.18, 0.32, "sine"],
    ],
  },
  // Falling low pair: the launch stopped.
  failed: {
    gain: 0.16,
    notes: [
      [233, 0, 0.16, "square"],
      [175, 0.18, 0.28, "square"],
    ],
  },
  // One soft ping: a notice arrived.
  notify: {
    gain: 0.16,
    notes: [
      [1318.5, 0, 0.22, "sine"],
      [1975.5, 0.05, 0.18, "sine"],
    ],
  },
};

let ctx: AudioContext | null = null;

function context(): AudioContext | null {
  if (typeof window === "undefined" || typeof window.AudioContext === "undefined") return null;
  ctx ??= new window.AudioContext();
  if (ctx.state === "suspended") void ctx.resume();
  return ctx;
}

/** Plays a cue now, at `volume` 0–100. Ignores prefs (used by the Settings preview). */
export function playCue(event: SoundEvent, volume: number): void {
  const ac = context();
  if (!ac || volume <= 0) return;
  const cue = CUES[event];
  const master = ac.createGain();
  master.gain.value = cue.gain * Math.min(1, volume / 100);
  master.connect(ac.destination);
  const t0 = ac.currentTime + 0.01;
  for (const [freq, at, len, wave] of cue.notes) {
    const osc = ac.createOscillator();
    const env = ac.createGain();
    osc.type = wave;
    osc.frequency.value = freq;
    const start = t0 + at;
    env.gain.setValueAtTime(0, start);
    env.gain.linearRampToValueAtTime(1, start + 0.012);
    env.gain.exponentialRampToValueAtTime(0.0001, start + len);
    osc.connect(env).connect(master);
    osc.start(start);
    osc.stop(start + len + 0.02);
  }
  const end = Math.max(...cue.notes.map(([, at, len]) => at + len));
  window.setTimeout(() => master.disconnect(), (end + 0.2) * 1000);
}

/** Plays a cue when the user's sound settings allow it. */
export function playSound(event: SoundEvent): void {
  const { enabled, volume, events } = usePrefs.getState().sounds;
  if (!enabled || !events[event]) return;
  try {
    playCue(event, volume);
  } catch {
    /* no audio device: stay silent */
  }
}
