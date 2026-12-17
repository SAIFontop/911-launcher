/** Motion tokens (DESIGN.md §6) for the Motion library. Seconds. */
export const ease = [0.22, 1, 0.36, 1] as const;
export const dur = { fast: 0.12, base: 0.22, slow: 0.42 } as const;

/** Page transition: fade + scale 0.98 → 1. */
export const pageTransition = {
  initial: { opacity: 0, scale: 0.98 },
  animate: { opacity: 1, scale: 1 },
  transition: { duration: dur.slow, ease },
} as const;
