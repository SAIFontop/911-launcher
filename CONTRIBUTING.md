# Contributing

1. Read `docs/SYSTEM.md` for the part you touch and `docs/DESIGN.md` for anything visible.
2. Keep every user-facing string in `ui/src/i18n` (English and Arabic); the tests fail on hard-coded text.
3. Before a pull request run:

   ```powershell
   pnpm typecheck; pnpm test
   cargo clippy --workspace -- -D warnings
   cargo test --workspace
   ```

4. Game data is changed only through the launcher's backup store, and `sv_pureLevel` must be respected.
   No ReShade, no ready-made graphics packs.
