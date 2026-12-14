# Shared water system

`water.js` contains the existing Pool wave and current solver, extracted without numerical changes. The module entry points in `scenes/shared-pool/` re-export these implementations.

The solver has no renderer or musical-input dependency. Each world owns its state.

Run `node scenes/shared-pool/waves.test.mjs` for the existing regression checks.
