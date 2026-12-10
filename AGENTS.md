# MapGyver 2

- Use the [MapGyver implementation plan](docs/plan/MapGyver_Implementation_Plan.md) and [status](docs/progress/mapgyver-status.md) to continue product work.
- Keep media composition, Matrix, screen policy, and specialized editors in this product. Use Golden's public runtime, parameter, and UI APIs. Shared code and generated contracts belong in Golden Core.
- Use standard Golden nodes and APIs for parameters, parameter groups, hierarchy, and item management. Parameter groups are real Golden Folder nodes, never Inspector-only sections or a parallel hierarchy.
- Model new authored features as Golden nodes with individually typed Golden parameters. Use those parameters for the Inspector, automation, history, and persistence. Serialized blobs are for compatibility imports only.
- Update the `golden/` pin only to a published, verified commit. Test ordinary authoring through the product's existing startup and automation entry points. Qualify installers and native hardware after the software checks pass.
- Stay on `main` in Golden unless the work needs a separate branch. When branch work is done, merge it into `main` and delete the temporary branch locally and remotely. Keep MapGyver pins fetchable.
- Run locked Cargo and npm checks with the pinned platform tools. Use `cargo fmt --all` for MapGyver and check Golden's formatting separately when changing the pin. Keep test code and fixtures under `tests/`.
- When pushing a new beta or committing and pushing all changes, clean the checkout's disposable build targets after the final local checks and before pushing. Preview with `npm run clean:preview`, then run `npm run clean` to retain installed dependencies and prepared SDKs. Keep required release artifacts and test evidence outside the targets before cleanup. Leave active builds and other worktrees alone, and report any deferred cleanup.
