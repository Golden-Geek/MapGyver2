# MapGyver 2

- Use [MapGyver status](docs/progress/mapgyver-status.md) and the plans and implementation records it links to when continuing product work.
- Keep media composition, Matrix, screen policy, and specialized editors in this product. Use Golden's public runtime, parameter, and UI APIs. Shared code and generated contracts belong in Golden Core.
- Use standard Golden nodes and APIs for parameters, parameter groups, hierarchy, and item management. Parameter groups are real Golden Folder nodes, never Inspector-only sections or a parallel hierarchy.
- Follow the [shared Golden application contracts](golden/docs/architecture/application-contracts.md) for container enablement. Leave folders and settings groups that only organize their contents non-disableable. Opt in with `can_be_disabled = true` only when turning the whole container and its contents off is meaningful, and use its built-in `enabled` state. Use a typed Boolean for a setting that switches a feature, surface, or output signal without disabling a container. Do not create an empty container just to hold an enable switch.
- When creating or finding UI icons, use filled glyphs. Use an outline style only if the user explicitly requests it.
- Model new authored features as Golden nodes with individually typed Golden parameters. Use those parameters for the Inspector, automation, history, and persistence. Serialized blobs are for compatibility imports only.
- Update the `golden/` pin only to a published, verified commit. Test ordinary authoring through the product's existing startup and automation entry points. Qualify installers and native hardware after the software checks pass.
- Stay on `main` in Golden unless the work needs a separate branch. When branch work is done, merge it into `main` and delete the temporary branch locally and remotely. Keep MapGyver pins fetchable.
- Run locked Cargo and npm checks with the pinned platform tools. Use `cargo fmt --all` for MapGyver and check Golden's formatting separately when changing the pin. Keep test code and fixtures under `tests/`.
- Keep tag-triggered CI to packaging, package smoke checks, signing, and publishing. Put feature-specific checks and independent native probes in the [manual qualification workflow](.github/workflows/mapgyver-qualification.yml).
- When pushing a new beta or committing and pushing all changes, clean the checkout's disposable build targets after the final local checks and before pushing. Preview with `npm run clean:preview`, then run `npm run clean` to retain installed dependencies and prepared SDKs. Keep required release artifacts and test evidence outside the targets before cleanup. Leave active builds and other worktrees alone, and report any deferred cleanup.

## Implementing plans in goal mode

- Keep [MapGyver status](docs/progress/mapgyver-status.md) current at each turn boundary. Follow its dated progress table with bars, percentages, and accepted gate counts, then its Past, Current, and Next sections. Count only accepted gates toward delivery and link to the verification evidence.
- At the end of each phase, run the applicable checks, update the status, and commit and push the phase changes and status update before starting the next phase.
- Work in turns. Yield after each phase or at a meaningful, verified checkpoint within a longer phase. Summarize progress and the next step, and keep the goal active while work remains so the next goal turn can continue automatically without a user prompt.
