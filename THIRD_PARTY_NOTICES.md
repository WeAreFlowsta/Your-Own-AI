# Third-party notices

Your Own AI stands on excellent open-source work. Bundled or downloaded
components and their licenses:

## Bundled with the app

- **llama.cpp** (`llama-server`) — MIT License. https://github.com/ggml-org/llama.cpp
- **Holochain** (`holochain`, `lair-keystore`) — Cryptographic Autonomy License 1.0. https://github.com/holochain/holochain
  The 0.7.1 conductor is built from the official 0.7.1 source with a small set of patches. The patches and the build are at https://github.com/WeAreFlowsta/holochain-build. The 0.6.1 conductor and both key stores are the official release binaries.
- **pdfium** (prebuilt binaries by bblanchon) — Apache License 2.0. https://github.com/bblanchon/pdfium-binaries

## Downloaded on demand (optional components)

- **Ocrs text-detection and text-recognition models** (© Robert Knight).
  Ocrs models (https://github.com/robertknight/ocrs-models), trained on the
  HierText dataset by Google Research. Licensed under CC BY-SA 4.0
  (https://creativecommons.org/licenses/by-sa/4.0/). Downloaded when you
  enable scanned-document OCR or install the document reader. The two files
  are unchanged copies, hosted on this project's release page
  (https://github.com/WeAreFlowsta/Your-Own-AI/releases/tag/reader-files-v1)
  because their maker asks anyone shipping an app to host their own. The
  ocrs engine itself (compiled into the app) is Apache-2.0 OR MIT.
  https://github.com/robertknight/ocrs
- **AI models** (GGUF chat models, embedding models, vision projectors)
  are downloaded from their publishers on Hugging Face under their own
  licenses, shown where applicable before download.

Full dependency license information for Rust crates and npm packages is
available from the standard manifests (`src-tauri/Cargo.toml`,
`package.json`).
