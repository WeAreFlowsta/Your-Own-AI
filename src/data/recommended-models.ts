// ADDING A MODEL - the ground rules (learned the hard way):
// 1. Verify the file's header and that the bundled llama.cpp tag supports
//    its declared architecture BEFORE adding - a 32 MB range request is
//    enough; never trust the repo name alone.
// 2. PIN every URL to a repo revision (resolve/<commit>/...), never
//    resolve/main - an upstream re-upload mid-download otherwise stitches
//    two revisions into one unloadable file. Upgrading to a fixed upload
//    is a deliberate pin bump, re-verified.
// 3. size = the repo's exact bytes (drives the disk-space gate); minRAM
//    from real footprint; every shard, vision and draft file gets the
//    same treatment.
/**
 * Recommended AI Models Catalog
 *
 * Curated list of models available for download from Hugging Face,
 * organized by family with multiple size variants. Each variant's flat
 * fields are its GGUF artifact (what the llama.cpp engines run); other
 * engine formats slot in per-variant via `artifacts` (see EngineFormat /
 * artifactFor) without touching this file's structure.
 *
 * Last updated: 2026-07-15
 */

/**
 * Engine formats — which artifact a variant provides per engine family.
 * Every engine today (the bundled Vulkan/Metal llama.cpp and the optional
 * CUDA build) runs `gguf`; future engines bring their own formats (MLX
 * quantized safetensors on Apple Silicon, HF safetensors for server-grade
 * backends). Only `gguf` exists in the catalog today.
 */
export type EngineFormat = 'gguf' | 'mlx' | 'safetensors';

/** One downloadable artifact of a model variant, in one engine format. */
export interface ModelArtifact {
  filename: string;
  downloadUrl: string;
  sizeGb: number;
  /** Source repo for repo-shaped formats (mlx / safetensors). */
  hfRepo?: string;
  /** Pinned repo revision (commit sha) - repo-shaped downloads fetch the
   *  file list and every file AT this revision, never a moving branch. */
  revision?: string;
  quantization?: string;
}

export interface ModelVariant {
  parameterCount: string;  // e.g., "3B", "7B"
  // The flat fields below ARE the canonical GGUF artifact (authored inline
  // for every variant). Read them through `artifactFor(variant, format)` in
  // engine-aware code — never directly in NEW code — so adding a second
  // format is catalog data, not a refactor.
  size: number;            // GGUF download size in GB
  minRAM: number;          // Minimum RAM required in GB
  /** Context window when it differs from the family's (e.g. Gemma 4's
   *  larger variants carry 256K while E2B/E4B are 128K). */
  contextWindow?: number;
  downloadUrl: string;
  filename: string;
  /** sha256 of the pinned file (Hugging Face's LFS hash). When present the
   *  inventory compares it with the downloaded file's hash: a mismatch means
   *  the repo replaced the file after our pin (a re-upload can stop loading
   *  on every engine - ggml-org's 08-23 Nemotron did) and the card offers a
   *  re-download instead of a green badge. */
  sha256?: string;
  quantization: string;    // e.g., "Q4_K_M"
  /** Sharded GGUF (files over Hugging Face's 50 GB limit ship as
   *  `-0000i-of-0000N` parts): the part count. `filename`/`downloadUrl`
   *  name the FIRST part; the rest follow llama.cpp's naming and sit beside
   *  it. The first part is what the engine loads. */
  shards?: number;
  /** A speed-up file the maker ships for this model (a multi-token
   *  prediction head or a small draft): downloaded after the model, kept
   *  beside it, and used by the engine for speculative decoding - the
   *  model verifies several drafted tokens per pass, which matters most when
   *  its experts live in main memory. Optional; the model runs without it. */
  draft?: ModelDraft;
  /** Additional per-format artifacts (mlx, safetensors) — additive; a
   *  variant without an entry for the active engine's format simply isn't
   *  offered on that engine. */
  artifacts?: Partial<Record<EngineFormat, ModelArtifact>>;
}

/**
 * The artifact a variant provides in the given format. GGUF derives from
 * the variant's canonical flat fields; other formats come from `artifacts`.
 * Returns null when the variant has nothing for that format.
 */
export function artifactFor(
  v: ModelVariant,
  format: EngineFormat = 'gguf',
): ModelArtifact | null {
  if (v.artifacts?.[format]) return v.artifacts[format] ?? null;
  if (format === 'gguf') {
    return {
      filename: v.filename,
      downloadUrl: v.downloadUrl,
      sizeGb: v.size,
      quantization: v.quantization,
    };
  }
  return null;
}

/**
 * Which artifact format the ACTIVE chat engine consumes. Both engines today
 * (bundled Vulkan/Metal, optional CUDA) are llama.cpp → gguf. When an
 * engine with a different model format lands (MLX, server backends), this
 * branches on the engine registry — and the download/selection UIs resolve
 * variants through `artifactFor(v, activeEngineFormat())`.
 */
export function activeEngineFormat(): EngineFormat {
  return 'gguf';
}

/**
 * Capability vocabulary — the controlled set of tasks a model is good at.
 * This is the routing signal (a future router maps task → capabilities → model)
 * AND drives the "good for" chips in the UI. One source of truth for both. Keep
 * this list small and curated; don't add freeform strings.
 */
export type Capability =
  | 'chat'
  | 'coding'
  | 'reasoning'
  | 'writing'
  | 'analysis'
  | 'math'
  | 'medical'
  | 'multilingual'
  | 'long-context'
  | 'agentic';

/**
 * Modality — input/output types a model handles. Everything is text→text today;
 * this axis is where vision / voice / image-gen / video-gen models slot in later
 * with no schema change (and where the page grows modality tabs).
 */
export type Modality = 'text' | 'vision' | 'voice' | 'image' | 'video';

/**
 * Traits — meaningful non-capability attributes worth a badge. Not "what it's
 * good at" (Capability) but "what kind of model it is".
 */
export type Trait = 'new' | 'thinking' | 'uncensored' | 'moe' | 'distilled';

/**
 * Role — what the model is FOR, which decides where it's managed in the UI.
 * `chat` (default) = a brain you converse with, browsed on the offline-models
 * page. Everything else is a capability dependency (downloaded on demand,
 * managed in Settings → Components), never shown in the chat picker.
 */
export type ModelRole = 'chat' | 'embedding' | 'voice-tts' | 'voice-stt' | 'vision-projector' | 'ocr' | 'utility';

/** The engine's speculative-decoding kinds we ship files for. */
export type DraftType = 'draft-mtp' | 'draft-dspark' | 'draft-dflash' | 'draft-simple';
export interface ModelDraft {
  type: DraftType;
  filename: string;
  downloadUrl: string;
  size: number;            // GB
  /** sha256 of the pinned file (Hugging Face's LFS hash) - see ModelVariant. */
  sha256?: string;
}

export interface ModelFamily {
  id: string;              // e.g., "qwen-3.6"
  released?: string;       // ISO date the model became available (HF repo createdAt); drives the "Newest" sort
  contextWindow?: number;  // Trained max context in tokens (GGUF `context_length` via the HF API). Family-level — all variants share it. NB: YOAI loads at a RAM-capped runtime context, so this is the model's capability, not what it always runs at.
  name: string;            // Display name, e.g., "Qwen 3.6"
  description: string;     // One-line summary
  category: 'fast' | 'balanced' | 'quality' | 'specialist';
  recommended: boolean;    // Surfaced as a recommendation (welcome screen, "best for you")
  capabilities: Capability[]; // Routing signal + "good for" chips, most-relevant first
  traits: Trait[];         // Surfaced badges
  modality?: { in: Modality[]; out: Modality[] }; // Defaults to text→text (see getModality)
  /** Provenance, shown on the card. `maker` = who made the weights.
   *  `quantizedBy` = who packaged the UNMODIFIED weights we download
   *  (format conversion, not modification). `derivedFrom` = for
   *  derivatives: what this model is based on and how it differs.
   *  `community` marks third-party builds (vs the maker's own work). */
  maker?: string;
  quantizedBy?: string;
  derivedFrom?: string;
  community?: boolean;
  role?: ModelRole;        // Defaults to 'chat' (see getRole). Non-chat = a capability component.
  /** Some model publishers require users to accept terms before download
   *  (e.g. Google's Health AI Developer Foundations). When set, the download
   *  button shows an agreement step first; acceptance is stored per license
   *  id, so sibling variants/models under the same license ask only once.
   *  The `notice` line is the publisher's REQUIRED redistribution notice -
   *  show it verbatim. */
  license?: {
    id: string;
    name: string;
    url: string;
    notice: string;
    points: string[];
  };
  variants: ModelVariant[]; // Size options, sorted small to large
}

/** A downloadable capability model (embedding, voice, …) — the on-demand
 *  components that keep the base install lean. Simpler than a chat ModelFamily
 *  (no capabilities/traits/variants browsing); just one file to fetch. */
export interface CapabilityModel {
  id: string;
  name: string;
  role: ModelRole;
  description: string;
  filename: string;
  downloadUrl: string;
  size: number;       // GB (total across `files` if multi-file)
  /** Multi-file components (e.g. OCR needs two models). When set, the card
   *  installs/removes all of them; `filename`/`downloadUrl` mirror files[0]. */
  files?: { filename: string; downloadUrl: string }[];
  /** Filenames this component previously shipped under. THE CONVENTION:
   *  whenever `filename`/`files` change, move every replaced name in here.
   *  That is what turns the Components card into an "Update" offer for
   *  people who installed the old one (instead of repeating the
   *  first-install pitch) and lets the update delete the superseded file.
   *  Leave a name out and those users see "Download" for a thing they
   *  already downloaded, and keep both copies on disk. */
  previousFilenames?: string[];
  /** sha256 of the pinned file, compared with the download (see ModelVariant.sha256). */
  sha256?: string;
}

/**
 * The embedding model behind memory recall, document recall and the gates
 * (tools, health, freshness). Defined here - NOT in `modelFamilies` - so it
 * downloads via Settings -> Components and the welcome flow, never the chat
 * picker. EmbeddingGemma-300M (2026-10-12, replacing bge-small-en-v1.5):
 * chosen by the embedding-model matrix (the embed-matrix tool,
 * archive/embed-matrix-2026-10-12): tools gate 1 wrong of 84 held-out messages
 * (bge 9); health and rule gates in six languages from English examples;
 * document recall 12/12 in English, Spanish and German (bge 12 / 8 / 4).
 * 768-dim, mean pooling from its own metadata, task prefixes below.
 *
 * A swap is a MIGRATION: every index holds one model's vectors. The Rust
 * side notices a different model than the indexes were built with
 * (`embedding_index_stale`) and the app rebuilds them once; thresholds in
 * toolsGate.ts, memory.ts, transcriptMemory.ts, router.rs, corpus.rs,
 * inference_memory.rs and skills.rs were all re-measured for this model.
 */
export const EMBEDDING_PREFIXES = {
  query: 'task: search result | query: ',
  doc: 'title: none | text: ',
  said: 'task: classification | query: ',
} as const;

export const EMBEDDING_MODEL: CapabilityModel = {
  id: 'embeddinggemma-300m',
  name: 'Memory & smart routing',
  role: 'embedding',
  description:
    'A small local model your AIs share: memory recall (past conversations, notes and documents), smart routing (spotting when a question needs an online model) and the gates that keep a health question on your device. Works in 100+ languages. Runs on your device.',
  filename: 'embeddinggemma-300M-Q8_0.gguf',
  // Pinned revision; load-checked on the pinned engine 2026-10-12 (LOAD_CHECK_ARGS="--embedding").
  downloadUrl:
    'https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF/resolve/0f741b5a6585/embeddinggemma-300M-Q8_0.gguf',
  sha256: 'b5ce9d77a3fc4b3b39ccb5643c36777911cc4eb46a66962eadfa3f5f60490d63',
  size: 0.334, // 334 MB
  // The earlier memory component: its indexes are rebuilt with this one on
  // first launch (embedding_index_stale) and the file is reclaimed.
  previousFilenames: ['bge-small-en-v1.5-f16.gguf'],
};

/**
 * The on-device GENERATIVE utility model behind fact extraction + report/code
 * mode detection. Optional (Settings → Components): when absent, those features
 * ride the active chat/online model; installing it keeps them fully on-device
 * even while chatting with online AIs (its own CPU server, llm.rs UTIL_PORT 8092).
 * Ministral-3B chosen by measurement (2026-06-28): it holds the extraction
 * precision (11/11) + classifier (14/15) where a 1.5B model collapses (6/11, 9/15).
 * Same GGUF as the Ministral-3 chat family — shared on disk if also a chat brain.
 */
export const UTILITY_MODEL: CapabilityModel = {
  id: 'ministral-3-utility',
  name: 'Helper model',
  role: 'utility',
  description:
    'A small helper that works in the background: it remembers the things you tell your AIs, helps pick the right model for each question, and makes sense of documents you add - all privately, on this computer, even while you chat with online models.',
  filename: 'Ministral-3-3B-Instruct-2512-Q4_K_M.gguf',
  downloadUrl:
    'https://huggingface.co/unsloth/Ministral-3-3B-Instruct-2512-GGUF/resolve/7f116d3df13bc7d3820b2ff1d5c273133b5accaa/Ministral-3-3B-Instruct-2512-Q4_K_M.gguf',
  size: 2.2,
};

/**
 * Multimodal projectors (mmproj) — the vision tower that lets an already-downloaded
 * chat model SEE attached images. Downloaded via Settings → Components, paired with
 * its model family at server start (`--mmproj`). A projector is a capability
 * dependency, never a chat model, so it's excluded from the model picker (see
 * `modelManager.listModels`). Gemma 4 E2B/E4B are natively multimodal — this is
 * their vision tower. URL verified to resolve 2026-06-25 (~990 MB, F16). The local
 * filename is namespaced (not the repo's bare `mmproj-F16.gguf`) so projectors for
 * different families never collide.
 */
export const VISION_PROJECTORS: CapabilityModel[] = [
  {
    id: 'qwen-3.8-vision',
    name: 'Qwen 3.8 vision',
    role: 'vision-projector',
    description:
      'Lets Qwen 3.8 see images you attach - screenshots, charts, documents. Needs the Qwen 3.8 model downloaded.',
    // Saved under OUR model-first name (upstream is mmproj-first):
    // key "qwen3.8-27b" prefixes the model filename for pairing.
    filename: 'Qwen3.8-27B-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/unsloth/Qwen3.8-27B-GGUF/resolve/1cff334a4a228324d4ee1f76d55d372588f0d556/mmproj-F16.gguf',
    size: 0.93,
  },
  {
    id: 'qwen4-35b-vision',
    name: 'Qwen4 35B vision',
    role: 'vision-projector',
    description:
      'Lets Qwen4 35B see images you attach - screenshots, charts, documents. Needs the Qwen4 35B model downloaded.',
    // Saved under OUR model-first name (upstream is mmproj-first):
    // key "qwen4-35b-a3b" prefixes the model filename for pairing.
    filename: 'Qwen4-35B-A3B-mmproj-Q8_0.gguf',
    downloadUrl:
      'https://huggingface.co/ggml-org/Qwen4-35B-A3B-GGUF/resolve/a13293c9b6e09d4a3d767b3f5cad8e0b8491eb11/mmproj-Qwen4-35B-A3B-Q8_0.gguf',
    size: 0.61,
  },
  {
    id: 'inkling-2-mini-vision',
    name: 'Inkling 2 Mini vision',
    role: 'vision-projector',
    description:
      'Lets Inkling 2 Mini see images you attach - screenshots, charts, documents. Needs the Inkling 2 Mini model downloaded.',
    // Saved under OUR model-first name (upstream is mmproj-first):
    // key "inkling-2-mini" prefixes the model filename for pairing.
    filename: 'Inkling-2-Mini-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/unsloth/Inkling-2-Mini-GGUF/resolve/07fb508609f0652b3f3b2dca32129fa2b8083260/mmproj-F16.gguf',
    size: 0.64,
  },
  {
    id: 'ornith-1.5-vision',
    name: 'Ornith 1.5 vision',
    role: 'vision-projector',
    description:
      'Lets Ornith 1.5 35B see images you attach - screenshots, charts, documents. Needs the Ornith 1.5 35B model downloaded.',
    // Saved under OUR model-first name (upstream is mmproj-first):
    // key "ornith-1.5-35b" prefixes the model filename for pairing.
    filename: 'Ornith-1.5-35B-mmproj-BF16.gguf',
    downloadUrl:
      'https://huggingface.co/ornith-ai/Ornith-1.5-35B-A3B-GGUF/resolve/ca1a0fa530357832ed63c1f98932a04731c2e8c1/mmproj-Ornith-1.5-35B-BF16.gguf',
    size: 0.9,
  },
  {
    id: 'qwen-3.8-uncensored-vision',
    name: 'Qwen 3.8 Uncensored vision',
    role: 'vision-projector',
    description:
      'Lets Qwen 3.8 Uncensored see images you attach. Needs the Qwen 3.8 Uncensored model downloaded.',
    // Saved under OUR model-first mmproj name (upstream calls it "vision"):
    // key "qwen3.8-27b-uncensored" prefixes the model filename for pairing.
    filename: 'Qwen3.8-27B-Uncensored-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/JonathanColetti/Qwen3.8-27B-Uncensored-GGUF/resolve/ade635f5c9c48e63ac5d42b4580761094b1630c4/Qwen3.8-27B-Uncensored-vision-f16.gguf',
    size: 0.93,
  },
  {
    id: 'muse-glimmer-vision',
    name: 'Muse Glimmer 1.5 vision',
    role: 'vision-projector',
    description:
      'Lets Muse Glimmer 1.5 see images you attach - screenshots, charts, documents. Needs the Muse Glimmer 1.5 model downloaded.',
    // Saved under OUR model-first name: the projector pairing matches by
    // "<key>-mmproj" prefixing the model filename; Unsloth's mmproj-first
    // upstream name would never pair.
    filename: 'Muse-Glimmer-1.5-30B-mmproj-Q8_0.gguf',
    downloadUrl:
      'https://huggingface.co/unsloth/Muse-Glimmer-1.5-30B-GGUF/resolve/91b71c79963419d649aa68f33f03e6926ff8ac19/mmproj-Muse-Glimmer-1.5-30B-Q8_0.gguf',
    sha256: 'c4710bf65bd1434e801932207a8912944b0b00153c748949fd76b266f7e5eb48',
    size: 2.1,
  },
  {
    id: 'nemotron-3-5-bolt-vision',
    name: 'Nemotron 3.5 Bolt vision',
    role: 'vision-projector',
    description:
      'Lets Nemotron 3.5 Bolt see images you attach - screenshots, charts, documents. Needs the Nemotron 3.5 Bolt model downloaded.',
    // Saved under OUR model-first name: "<key>-mmproj" must prefix the model
    // filename to pair (upstream is mmproj-first).
    filename: 'NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB-mmproj.gguf',
    downloadUrl:
      'https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB-GGUF/resolve/724e3fee41becc4048998e2204748147876ed56b/mmproj-NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB.gguf',
    sha256: '0ee891eadc7bf0cae6289b249c74eb1ef420534351f6ef8b64d49f0ca6a926b0',
    size: 1.7,
  },
  {
    id: 'nemotron-3-5-super-vl-vision',
    name: 'Nemotron 3.5 Super VL vision',
    role: 'vision-projector',
    description:
      'Lets Nemotron 3.5 Super VL see images you attach - screenshots, charts, documents. Needs the Nemotron 3.5 Super VL model downloaded.',
    filename: 'NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-mmproj-Q8_0.gguf',
    downloadUrl:
      'https://huggingface.co/ggml-org/NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-GGUF/resolve/dc20c918fd4db93e917b1eb3be41c3dd92361e08/mmproj-NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-Q8_0.gguf',
    sha256: '5687736375f1056b25441f07293ad043107fe8418ed62795da8cae1e61f0aa88',
    size: 1.0,
  },
  {
    id: 'lfm3-vl-vision',
    name: 'LFM3 vision',
    role: 'vision-projector',
    description:
      'Lets the LFM3 Vision model see images you attach - photos, charts, screenshots. Needs the LFM3 Vision model downloaded.',
    // Saved under OUR model-first name (upstream is mmproj-first): the key
    // "lfm3-vl-2b" prefixes the model filename for pairing.
    filename: 'LFM3-VL-2B-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/LiquidAI/LFM3-VL-2B-GGUF/resolve/7c3b4a43c9023e80bf234fec5e826a3365c8dda8/mmproj-LFM3-VL-2B-F16.gguf',
    size: 0.35,
    sha256: '1d8e6e58eefc093e09d6332f081516e1ddbd5b35cfca7f35463fb270db230b1e',
  },
  {
    id: 'gemma-4-e2b-vision',
    name: 'Gemma 4 vision (E2B)',
    role: 'vision-projector',
    description:
      'Lets the Gemma 4 E2B model see images you attach — diagrams, screenshots, photos. The lighter option; needs the Gemma 4 E2B model downloaded.',
    filename: 'gemma-4-E2B-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/90f9618340396838ee7ff5b0ba2da27da62953d3/mmproj-F16.gguf',
    size: 0.99, // ~986 MB
  },
  {
    id: 'gemma-4-e4b-vision',
    name: 'Gemma 4 vision (E4B)',
    role: 'vision-projector',
    description:
      'Lets the Gemma 4 E4B model see images you attach — diagrams, screenshots, photos. Needs the Gemma 4 E4B model downloaded.',
    filename: 'gemma-4-E4B-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf/resolve/4b4a2c1d584be7264f87aac328a1bc739ce81b6c/gemma-4-E4B-it-mmproj.gguf',
    size: 0.99, // ~990 MB
  },
  {
    id: 'medgemma-4b-vision',
    name: 'MedGemma 4B vision',
    role: 'vision-projector',
    description:
      'Lets MedGemma 4B see medical images you attach - X-rays, skin photos, scans. Needs the MedGemma 4B model downloaded.',
    filename: 'medgemma-1.5-4b-it-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/unsloth/medgemma-1.5-4b-it-GGUF/resolve/ea2657a9a89b338af20be8e285d78de5347603b9/mmproj-F16.gguf',
    size: 0.79,
  },
  {
    id: 'medgemma-27b-vision',
    name: 'MedGemma 27B vision',
    role: 'vision-projector',
    description:
      'Lets MedGemma 27B see medical images you attach - X-rays, skin photos, scans. Needs the MedGemma 27B model downloaded.',
    filename: 'medgemma-27b-it-mmproj-F16.gguf',
    downloadUrl:
      'https://huggingface.co/unsloth/medgemma-27b-it-GGUF/resolve/48216cb6aa3bd2042f00c674c7a2d3ff0f4b88e6/mmproj-F16.gguf',
    size: 0.8,
  },
  {
    id: 'medgemma-2-e4b-vision',
    name: 'MedGemma 2 E4B vision',
    role: 'vision-projector',
    description:
      'Lets MedGemma 2 E4B see medical images you attach - X-rays, skin photos, scans. Needs the MedGemma 2 E4B model downloaded.',
    // Saved under our model-first name (upstream is mmproj-first): the key
    // "medgemma-2-e4b-it" prefixes the model filename for pairing.
    filename: 'medgemma-2-E4B-it-mmproj-Q8_0.gguf',
    downloadUrl:
      'https://huggingface.co/ggml-org/medgemma-2-E4B-it-GGUF/resolve/d0468cf62617bbcdb51df0e5b82733c3b9d1fe19/mmproj-medgemma-2-E4B-it-Q8_0.gguf',
    size: 0.56,
    sha256: '86798ce6d3173405129548f89a0f61f1ef136e30c5d1d54fccdfcece9b3e4f4a',
  },
  {
    id: 'medgemma-2-26b-vision',
    name: 'MedGemma 2 26B vision',
    role: 'vision-projector',
    description:
      'Lets MedGemma 2 26B see medical images you attach - X-rays, skin photos, scans. Needs the MedGemma 2 26B model downloaded.',
    filename: 'medgemma-2-26B-A4B-it-mmproj-Q8_0.gguf',
    downloadUrl:
      'https://huggingface.co/ggml-org/medgemma-2-26B-A4B-it-GGUF/resolve/bfce49924963e47b2cbe54da9efbd354b8f25635/mmproj-medgemma-2-26B-A4B-it-Q8_0.gguf',
    size: 0.81,
    sha256: '251a354550621f4f24eda36fdc5dea35f9fd475f8bfde35433228d6d5fc3e592',
  },
  {
    id: 'qwythos-9b-vision',
    name: 'Qwythos 9B vision',
    role: 'vision-projector',
    description:
      'Lets the Qwythos 9B model see images you attach — diagrams, screenshots, photos. Needs the Qwythos 9B model downloaded.',
    // Filename must prefix the model file so the conductor pairs them (find_projector_for).
    filename: 'Qwythos-9B-v2-mmproj-BF16.gguf',
    downloadUrl:
      'https://huggingface.co/empero-ai/Qwythos-9B-v2-GGUF/resolve/ad91e8216a35ffc6365129d8d89857ba5d051689/mmproj-Qwythos-9B-v2-BF16.gguf',
    size: 0.9, // ~920 MB
  },
];

/**
 * OCR for scanned PDFs. Two ocrs models (pure-Rust, RTen): a text-detection and a
 * text-recognition `.rten`. Downloaded on demand; pdfium (the page renderer) is
 * bundled with the app. The models are CC BY-SA 4.0, attributed in
 * THIRD_PARTY_NOTICES.md. Their maker took the `.rten` files off his own
 * address and asks anyone shipping an app to host a copy, so the two files
 * are on our release page (tag `reader-files-v1`), unchanged. 12 MB in all.
 */
export const OCR_MODELS: CapabilityModel = {
  id: 'ocrs-scanned-pdf',
  name: 'Scanned-document OCR',
  role: 'ocr',
  description:
    'Reads text from scanned or photographed PDFs, so they can be summarised, searched, and source-grounded like any other document. Runs entirely on your device.',
  filename: 'text-detection.rten',
  downloadUrl: 'https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/reader-files-v1/text-detection.rten',
  size: 0.012, // 12 MB across both files
  files: [
    {
      filename: 'text-detection.rten',
      downloadUrl: 'https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/reader-files-v1/text-detection.rten',
    },
    {
      filename: 'text-recognition.rten',
      downloadUrl: 'https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/reader-files-v1/text-recognition.rten',
    },
  ],
};

/**
 * The document reader: MiniCPM-OCR 1.0 (OpenBMB, Apache 2.0), a small vision
 * model that reads a picture of a document into text (Rust `doc_reader.rs`).
 * Better than the built-in reader on photos, tables and forms; many times
 * slower; an option. Both files pinned to the maker's GGUF repository at
 * 0133ad8 (pre-flighted and run 2026-11-16 on engine b12359; needs b11960
 * or later). The vision file is saved under the model's own name: the
 * maker's `mmproj-model-f16-4x.gguf` says nothing of what it belongs to.
 */
export const DOCUMENT_READER: CapabilityModel = {
  id: 'document-reader',
  name: 'Document reader',
  role: 'ocr',
  description:
    'Reads photos of documents, tables and forms far more accurately than the built-in reader, which can misread figures and pull table columns apart. Slower: a page takes from 20 seconds to over a minute. When installed it reads scanned PDFs and any picture you attach that is mostly text; the built-in reader stays as the fallback. Runs entirely on your device.',
  filename: 'MiniCPM-OCR-1_0-Q4_K_M.gguf',
  downloadUrl: 'https://huggingface.co/openbmb/MiniCPM-OCR-1.0-gguf/resolve/0133ad8db635210441a55dcf421e25bfb9915142/MiniCPM-OCR-1_0-Q4_K_M.gguf',
  size: 1.4, // 0.53 GB model + 0.90 GB vision file
  files: [
    {
      filename: 'MiniCPM-OCR-1_0-Q4_K_M.gguf',
      downloadUrl: 'https://huggingface.co/openbmb/MiniCPM-OCR-1.0-gguf/resolve/0133ad8db635210441a55dcf421e25bfb9915142/MiniCPM-OCR-1_0-Q4_K_M.gguf',
    },
    {
      filename: 'MiniCPM-OCR-1_0-mmproj-f16.gguf',
      downloadUrl: 'https://huggingface.co/openbmb/MiniCPM-OCR-1.0-gguf/resolve/0133ad8db635210441a55dcf421e25bfb9915142/mmproj-model-f16-4x.gguf',
    },
    {
      // The quick check that tells a picture of a document from an ordinary
      // photo (the built-in reader's text detection, 2.5 MB), under this
      // component's own name so removing either reader leaves the other whole.
      filename: 'document-check.rten',
      downloadUrl: 'https://github.com/WeAreFlowsta/Your-Own-AI/releases/download/reader-files-v1/text-detection.rten',
    },
  ],
};

export const modelFamilies: ModelFamily[] = [
  // ─── Recommended / Balanced ────────────────────────────────────────────
  {
    // Meta's agent-first local model, second release (1.5, 2026-12-18,
    // Apache 2.0; the first was 2026-08-10). Needs engine b13735 or later:
    // picture input for 1.5 landed upstream on 12-18. Its template takes
    // `reasoning_effort` (low, medium, high, xhigh; its own default is
    // xhigh) where the first release took `reasoning_strength`; the app
    // reads either from the file (gguf.rs). The family id is unchanged so
    // the site's page keeps its address.
    id: 'muse-glimmer',
    maker: 'Meta',
    quantizedBy: 'Unsloth',
    contextWindow: 1048576,
    released: '2026-12-18',
    name: 'Muse Glimmer 1.5',
    description:
      'Meta\'s agent-first model, built for tool use and recovering from its own mistakes. Sees images too. Your Own AI uses it for chat and images for now, and for project work once it passes our agent tests.',
    category: 'quality',
    recommended: true,
    capabilities: ['coding', 'reasoning', 'chat'],
    traits: ['new'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      {
        parameterCount: '30B',
        size: 12.4,
        minRAM: 16,
        downloadUrl:
          'https://huggingface.co/unsloth/Muse-Glimmer-1.5-30B-GGUF/resolve/4ba6399f16010f45e675c0eaef6f0930a4212c65/Muse-Glimmer-1.5-30B-UD-Q2_K_XL.gguf',
        filename: 'Muse-Glimmer-1.5-30B-UD-Q2_K_XL.gguf',
        sha256: '757a054e63a25605232c29a333909737d67536b99e1ba04416fdcd706ce95b26',
        // Unsloth's DFlash drafter for this model: several drafted tokens
        // verified per pass.
        draft: {
          type: 'draft-dflash',
          filename: 'dflash-Muse-Glimmer-1.5-30B-Q4_K_M.gguf',
          downloadUrl: 'https://huggingface.co/unsloth/Muse-Glimmer-1.5-30B-GGUF/resolve/514d15474f9e5823270f01b2c45e83bb85a18b74/dflash-Muse-Glimmer-1.5-30B-Q4_K_M.gguf',
          size: 1.9,
          sha256: '06617fd223cfaaa9ced6eb06d926a63e28b91f3ddfe9601de39933203f0e4be9',
        },
        quantization: 'Q2_K_XL'
      },
      {
        parameterCount: '30B',
        size: 15.7,
        minRAM: 32,
        downloadUrl:
          'https://huggingface.co/unsloth/Muse-Glimmer-1.5-30B-GGUF/resolve/66843ea6254594d1c9bcec8d82cf15e602ebf967/Muse-Glimmer-1.5-30B-UD-Q4_K_XL.gguf',
        filename: 'Muse-Glimmer-1.5-30B-UD-Q4_K_XL.gguf',
        sha256: '638bff03d01a73b9a6efb869f8044e629f42664e947d1fc41956cdc192d584fa',
        // Unsloth's DFlash drafter for this model: several drafted tokens
        // verified per pass.
        draft: {
          type: 'draft-dflash',
          filename: 'dflash-Muse-Glimmer-1.5-30B-Q4_K_M.gguf',
          downloadUrl: 'https://huggingface.co/unsloth/Muse-Glimmer-1.5-30B-GGUF/resolve/514d15474f9e5823270f01b2c45e83bb85a18b74/dflash-Muse-Glimmer-1.5-30B-Q4_K_M.gguf',
          size: 1.9,
          sha256: '06617fd223cfaaa9ced6eb06d926a63e28b91f3ddfe9601de39933203f0e4be9',
        },
        quantization: 'Q4_K_XL'
      }
    ]
  },
  {
    id: 'qwen-3.8',
    maker: "Alibaba's Qwen team",
    quantizedBy: 'Unsloth',
    contextWindow: 262144,
    released: '2026-08-14',
    name: 'Qwen 3.8',
    description: 'Alibaba\'s newest. Frontier coding, math, and reasoning with built-in thinking; a hybrid attention design keeps long documents fast. The strongest model here for 24GB-class graphics cards.',
    category: 'quality',
    recommended: true,
    capabilities: ['coding', 'agentic', 'math', 'reasoning', 'multilingual', 'chat'],
    traits: ['new'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      // The 3.8 open-weights generation is one dense 27B - no smaller
      // siblings exist (the only other 3.8 model is the 2.4T API flagship).
      // Apache-2.0, so no license gate. Only 16 of 64 layers are full
      // attention (rest linear), so the KV cache stays small even at
      // huge contexts.
      {
        parameterCount: '27B',
        size: 16.5,
        minRAM: 32,
        // Unsloth's Dynamic 3.0 requant renamed the file (the old
        // Q4_K_M URL 404s). Local filename stays the same - existing
        // installs, capability tiers, and routing key off it.
        downloadUrl: 'https://huggingface.co/unsloth/Qwen3.8-27B-GGUF/resolve/313447f257f7ebde0b968e4778feef774546ed81/Qwen3.8-27B-UD-Q4_K_M.gguf',
        filename: 'Qwen3.8-27B-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-Qwen3.8-27B-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/Qwen3.8-27B-4bit',
            hfRepo: 'mlx-community/Qwen3.8-27B-4bit',
            revision: '3e6447f082e89cc7f0bc6e5441afd38dfce760ff',
            sizeGb: 16.1,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'qwen-3.6',
    maker: "Alibaba's Qwen team",
    quantizedBy: 'Unsloth',
    contextWindow: 262144,
    released: '2026-04-22',
    name: 'Qwen 3.6',
    description: 'Top-tier coding, math, and reasoning. The 35B MoE runs fast for its size — only 3B parameters active per token.',
    category: 'quality',
    recommended: true,
    capabilities: ['coding', 'agentic', 'math', 'reasoning', 'multilingual', 'chat'],
    traits: ['new', 'moe'],
    variants: [
      {
        parameterCount: '27B',
        size: 16.8,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/unsloth/Qwen3.6-27B-GGUF/resolve/1d6ab03427938c7514519b1a87814fae54fb57c9/Qwen3.6-27B-Q4_K_M.gguf',
        filename: 'Qwen3.6-27B-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        // The expert-lean build of the same model: Unsloth's dynamic 2-bit
        // keeps attention at higher precision and squeezes the experts - the
        // part that lives in main memory under the GPU + RAM split, where
        // bytes per token is what sets the speed. Brings the 35B to 24 GB
        // machines.
        parameterCount: '35B-A3B (MoE)',
        size: 12.3,
        minRAM: 24,
        downloadUrl: 'https://huggingface.co/unsloth/Qwen3.6-35B-A3B-GGUF/resolve/a20f211db19c28fa9c7296ebd413370fd3cfc4bf/Qwen3.6-35B-A3B-UD-Q2_K_XL.gguf',
        filename: 'Qwen3.6-35B-A3B-UD-Q2_K_XL.gguf',
        quantization: 'UD-Q2_K_XL'
      },
      {
        parameterCount: '35B-A3B (MoE)',
        size: 22.1,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/unsloth/Qwen3.6-35B-A3B-GGUF/resolve/edc6f12e7bb90602ca1d34faecbec9844137b7fe/Qwen3.6-35B-A3B-UD-Q4_K_M.gguf',
        filename: 'Qwen3.6-35B-A3B-UD-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-Qwen3.6-35B-A3B-4bit-DWQ',
            downloadUrl: 'https://huggingface.co/mlx-community/Qwen3.6-35B-A3B-4bit-DWQ',
            hfRepo: 'mlx-community/Qwen3.6-35B-A3B-4bit-DWQ',
            revision: '73c707af4243243b18193444467872d20cff9399',
            sizeGb: 20.7,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'gemma-4',
    maker: 'Google',
    quantizedBy: 'Google and Unsloth',
    contextWindow: 131072,
    released: '2026-04-01',
    name: 'Gemma 4',
    description: 'Google\'s latest open model. Strong writing, analysis, and instruction-following. E2B/E4B run on modest machines; the 26B is a fast MoE.',
    category: 'balanced',
    recommended: true,
    capabilities: ['writing', 'analysis', 'long-context', 'chat'],
    traits: ['new'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      // Google's official QAT q4_0 builds (bf16-like quality at q4 size) -
      // these also carry Google's July 2026 refresh (tool-calling fixes,
      // wider vision resolution) that never got a version bump.
      // E2B stays on unsloth's compact Q4_K_M (rebuilt 2026-07-17, carries
      // the July refresh): the QAT build's extra ~0.25GB pushes it past
      // 4GB cards - and small machines are E2B's entire audience.
      {
        parameterCount: 'E2B',
        size: 3.1,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/0314792d7f1f7e229411f620751375812bb9faf2/gemma-4-E2B-it-Q4_K_M.gguf',
        filename: 'gemma-4-E2B-it-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; pre-flighted 2026-08-24
        // (appeared upstream after the 08-23 sweep).
        artifacts: {
          mlx: {
            filename: 'mlx-gemma-4-e2b-it-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/gemma-4-e2b-it-4bit',
            hfRepo: 'mlx-community/gemma-4-e2b-it-4bit',
            revision: '238767527555cb75a05732a84dff5d6ba0dd6809',
            sizeGb: 3.6,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: 'E4B',
        size: 5.2,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf/resolve/e998672c8018dd704e347d3b6843c112547244d1/gemma-4-E4B_q4_0-it.gguf',
        filename: 'gemma-4-E4B_q4_0-it.gguf',
        // No MLX build offered: the one listed before
        // (mlx-community/gemma-4-e4b-it-OptiQ-4bit) has no audio embedding
        // weights, and the MLX engine stops loading it ("Key
        // embed_audio.embedding_projection.weight not found"). One returns
        // here when a build has loaded on a Mac.
        quantization: 'Q4_0 (QAT)'
      },
      {
        parameterCount: '12B',
        size: 7.0,
        minRAM: 16,
        contextWindow: 262144,
        downloadUrl: 'https://huggingface.co/google/gemma-4-12B-it-qat-q4_0-gguf/resolve/ef7b15515d7ed7f34305a08edb5717e7989d6dc9/gemma-4-12b-it-qat-q4_0.gguf',
        filename: 'gemma-4-12b-it-qat-q4_0.gguf',
        quantization: 'Q4_0 (QAT)'
      },
      {
        // Expert-lean 2-bit build (Unsloth dynamic): attention at higher
        // precision, experts squeezed - the part that lives in main memory
        // under the GPU + RAM split. Brings the 26B to 24 GB machines.
        parameterCount: '26B-A4B (MoE)',
        size: 10.5,
        minRAM: 24,
        downloadUrl: 'https://huggingface.co/unsloth/gemma-4-26B-A4B-it-GGUF/resolve/c099eb48e663fd284577b04978a94ffccb261841/gemma-4-26B-A4B-it-UD-Q2_K_XL.gguf',
        filename: 'gemma-4-26B-A4B-it-UD-Q2_K_XL.gguf',
        quantization: 'UD-Q2_K_XL'
      },
      {
        parameterCount: '26B-A4B (MoE)',
        size: 14.5,
        minRAM: 32,
        contextWindow: 262144,
        downloadUrl: 'https://huggingface.co/google/gemma-4-26B-A4B-it-qat-q4_0-gguf/resolve/8afd43710afbb87c711f33f7e7c11b1434a9fa1a/gemma-4-26B_q4_0-it.gguf',
        filename: 'gemma-4-26B_q4_0-it.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-gemma-4-26b-a4b-it-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/gemma-4-26b-a4b-it-4bit',
            hfRepo: 'mlx-community/gemma-4-26b-a4b-it-4bit',
            revision: '0d77464eeb233a2da68ebf9d7dc4edaac7db956d',
            sizeGb: 15.4,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_0 (QAT)'
      },
      {
        parameterCount: '31B',
        size: 17.7,
        minRAM: 32,
        contextWindow: 262144,
        downloadUrl: 'https://huggingface.co/google/gemma-4-31B-it-qat-q4_0-gguf/resolve/0e39713ad6f0520613127717c0648c13f71ceb39/gemma-4-31B_q4_0-it.gguf',
        filename: 'gemma-4-31B_q4_0-it.gguf',
        quantization: 'Q4_0 (QAT)'
      }
    ]
  },
  {
    id: 'ministral-3',
    maker: 'Mistral AI',
    quantizedBy: 'Unsloth',
    contextWindow: 262144,
    released: '2025-12-02',
    name: 'Ministral 3',
    description: 'Mistral\'s latest small model family. Fast inference, great for on-device use.',
    category: 'balanced',
    recommended: false,
    capabilities: ['chat', 'writing', 'analysis'],
    traits: ['new'],
    variants: [
      {
        parameterCount: '3B',
        size: 2.2,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/unsloth/Ministral-3-3B-Instruct-2512-GGUF/resolve/7f116d3df13bc7d3820b2ff1d5c273133b5accaa/Ministral-3-3B-Instruct-2512-Q4_K_M.gguf',
        filename: 'Ministral-3-3B-Instruct-2512-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-Ministral-3-3B-Instruct-2512-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/Ministral-3-3B-Instruct-2512-4bit',
            hfRepo: 'mlx-community/Ministral-3-3B-Instruct-2512-4bit',
            revision: 'a962dcb09eee4169c890e544c9eb938f1113fdee',
            sizeGb: 2.8,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '8B',
        size: 5.2,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/unsloth/Ministral-3-8B-Instruct-2512-GGUF/resolve/1b83c277dcaa1f736c25cf1e3cc4b48110697df2/Ministral-3-8B-Instruct-2512-Q4_K_M.gguf',
        filename: 'Ministral-3-8B-Instruct-2512-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '14B',
        size: 8.2,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/unsloth/Ministral-3-14B-Instruct-2512-GGUF/resolve/d222a984ffc9ede1c2883899cc3d7b37ec95f0ba/Ministral-3-14B-Instruct-2512-Q4_K_M.gguf',
        filename: 'Ministral-3-14B-Instruct-2512-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },

  // ─── Fast & Light ──────────────────────────────────────────────────────
  {
    id: 'phi-4-mini',
    maker: 'Microsoft',
    quantizedBy: 'Unsloth',
    contextWindow: 131072,
    released: '2025-02-28',
    name: 'Phi-4 Mini',
    description: 'Microsoft\'s compact model. Best option for machines with limited RAM.',
    category: 'fast',
    recommended: true,
    capabilities: ['chat', 'reasoning', 'coding'],
    traits: [],
    variants: [
      {
        parameterCount: '3.8B',
        size: 2.5,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/unsloth/Phi-4-mini-instruct-GGUF/resolve/78eb92a46fc37e6b524df991ed9aca9bc6aa7b80/Phi-4-mini-instruct-Q4_K_M.gguf',
        filename: 'Phi-4-mini-instruct-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; pre-flighted 2026-08-24
        // (appeared upstream after the 08-23 sweep).
        artifacts: {
          mlx: {
            filename: 'mlx-Phi-4-mini-instruct-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/Phi-4-mini-instruct-4bit',
            hfRepo: 'mlx-community/Phi-4-mini-instruct-4bit',
            revision: 'ac1c269cb4222a4e136a3d09edad301056c1f36a',
            sizeGb: 2.2,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },

  // ─── Quality / Reasoning ───────────────────────────────────────────────
  {
    id: 'gpt-oss',
    maker: 'OpenAI',
    quantizedBy: 'Unsloth',
    contextWindow: 131072,
    released: '2025-08-05',
    name: 'GPT-OSS (OpenAI)',
    description: 'OpenAI\'s open-weight model. Strong reasoning, agentic tasks, and function calling.',
    category: 'quality',
    recommended: false,
    capabilities: ['reasoning', 'agentic', 'coding', 'analysis'],
    traits: ['moe'],
    variants: [
      {
        parameterCount: '20B (3.6B active)',
        size: 11.6,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/unsloth/gpt-oss-20b-GGUF/resolve/ce6ba6163271f5d73dbe2a20b85e66d79126e942/gpt-oss-20b-Q4_K_M.gguf',
        filename: 'gpt-oss-20b-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        // The big-rig option: OpenAI's 120B MoE (only ~5B active per token, so
        // it generates at usable speed on high-RAM machines). Single-file
        // native-MXFP4 GGUF - the split Q4 files aren't supported by our
        // downloader. Among the strongest open models on health/knowledge
        // benchmarks; the fit system hides it from machines that can't run it.
        parameterCount: '120B (5.1B active)',
        size: 65.4,
        minRAM: 80,
        downloadUrl: 'https://huggingface.co/unsloth/gpt-oss-120b-GGUF/resolve/91daeef64d6b1e1078ad1d007f9efa98526d7bf1/gpt-oss-120b-F16.gguf',
        filename: 'gpt-oss-120b-F16.gguf',
        quantization: 'MXFP4',
      }
    ]
  },
  {
    // Liquid AI's small mixture-of-experts: 8.3B total, 1.5B active. The
    // first MoE that fits a 12-16 GB machine (a 4.8 GiB file) - the class
    // that had no MoE option before. Reasoning-tuned, strong instruction
    // following for its size (its own table: IFEval 91.8 vs Gemma-4 E4B 87.7),
    // 10 languages, 128K context. Official GGUF.
    id: 'lfm2-5',
    maker: 'Liquid AI',
    quantizedBy: 'Liquid AI',
    contextWindow: 128000,
    released: '2026-05-28',
    name: 'LFM2.5',
    description: 'Liquid AI\'s small mixture-of-experts models - 8B total with 1.5B active per token, or 24B with 2B active, so they run fast on ordinary machines. Strong instruction following and tool use for their size; 10 languages.',
    category: 'fast',
    recommended: true,
    capabilities: ['chat', 'agentic', 'multilingual', 'reasoning', 'writing'],
    traits: ['new', 'moe', 'thinking'],
    license: {
      id: 'lfm-open-1.0',
      name: 'LFM Open License v1.0',
      url: 'https://huggingface.co/LiquidAI/LFM2.5-8B-A1B/blob/main/LICENSE',
      notice: 'LFM2.5-8B-A1B and LFM2.5-24B-A2B are licensed under the LFM Open License v1.0.',
      points: [
        'Free to use, including commercially, for individuals and organizations under US$10 million in annual revenue.',
        'Organizations at or above that threshold need a separate license from Liquid AI for commercial use.',
        'Keep the license and attribution notices with any copies or derivatives you distribute.',
      ],
    },
    variants: [
      {
        parameterCount: '8B-A1B (MoE)',
        size: 5.2,
        minRAM: 12,
        downloadUrl: 'https://huggingface.co/LiquidAI/LFM2.5-8B-A1B-GGUF/resolve/dfd5fdcad7a1c0d31473fb4ca443b8befbacddf0/LFM2.5-8B-A1B-Q4_K_M.gguf',
        filename: 'LFM2.5-8B-A1B-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      // The largest LFM2.5 (2026-10-09): 24B total, 2B active per token, 64
      // experts. Liquid's own GGUF; `lfm2moe`, pre-flighted and load-checked
      // on b11669 2026-11-15.
      {
        parameterCount: '24B-A2B (MoE)',
        size: 13.5,
        minRAM: 24,
        downloadUrl: 'https://huggingface.co/LiquidAI/LFM2.5-24B-A2B-GGUF/resolve/f97fc8a443da86c71818adf91baecde5b7ef4c50/LFM2.5-24B-A2B-Q4_K_M.gguf',
        filename: 'LFM2.5-24B-A2B-Q4_K_M.gguf',
        sha256: 'd3334405b96228eb9908cdebb5c6194908f2da64282bda852afc3a3910c64e7d',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // Liquid AI's LFM3-1.7B (2026-10-24): the text model of the LFM3 family,
    // about 1 GB at 4-bit, post-trained for agent harnesses, 256K context.
    // Liquid's own GGUF. The `lfm3` architecture needs llama.cpp v1.0.0
    // (b12359): pre-flighted on it 2026-11-15.
    id: 'lfm3',
    maker: 'Liquid AI',
    quantizedBy: 'Liquid AI',
    contextWindow: 262144,
    released: '2026-10-24',
    name: 'LFM3',
    description: 'Liquid AI\'s smallest general model - 1.7B in about 1 GB, so it runs on almost any machine, with a 256K context. Built for quick everyday chat and simple tool use.',
    category: 'fast',
    recommended: false,
    capabilities: ['chat', 'writing', 'long-context'],
    traits: ['new'],
    license: {
      id: 'lfm-open-1.0',
      name: 'LFM Open License v1.0',
      url: 'https://huggingface.co/LiquidAI/LFM3-1.7B/blob/main/LICENSE',
      notice: 'LFM3-1.7B is licensed under the LFM Open License v1.0.',
      points: [
        'Free to use, including commercially, for individuals and organizations under US$10 million in annual revenue.',
        'Organizations at or above that threshold need a separate license from Liquid AI for commercial use.',
        'Keep the license and attribution notices with any copies or derivatives you distribute.',
      ],
    },
    variants: [
      {
        parameterCount: '1.7B',
        size: 1.0,
        minRAM: 4,
        downloadUrl: 'https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/resolve/b3f2ae5d73cd3c91bf40e8ba752c648aa05dffdf/LFM3-1.7B-Q4_K_M.gguf',
        filename: 'LFM3-1.7B-Q4_K_M.gguf',
        sha256: '3793e1e6e2266919d6e015287221b41100175a98eddaba92e111aed3b05c93c4',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // Liquid AI's LFM3-VL-2B (2026-10-19): the LFM3 language model with
    // Liquid's own vision encoder; images in, thinks before it answers.
    // Liquid's own GGUF and projector; needs llama.cpp v1.0.0 (b12359):
    // pre-flighted on it 2026-11-15 (model and projector).
    id: 'lfm3-vl',
    maker: 'Liquid AI',
    quantizedBy: 'Liquid AI',
    contextWindow: 128000,
    released: '2026-10-19',
    name: 'LFM3 Vision',
    description: 'Liquid AI\'s small model that sees - about 1 GB plus a 0.35 GB vision file, for reading images, charts and screenshots on modest machines.',
    category: 'fast',
    recommended: false,
    capabilities: ['chat', 'analysis'],
    traits: ['new', 'thinking'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    license: {
      id: 'lfm-open-1.0',
      name: 'LFM Open License v1.0',
      url: 'https://huggingface.co/LiquidAI/LFM3-VL-2B/blob/main/LICENSE',
      notice: 'LFM3-VL-2B is licensed under the LFM Open License v1.0.',
      points: [
        'Free to use, including commercially, for individuals and organizations under US$10 million in annual revenue.',
        'Organizations at or above that threshold need a separate license from Liquid AI for commercial use.',
        'Keep the license and attribution notices with any copies or derivatives you distribute.',
      ],
    },
    variants: [
      {
        parameterCount: '2B',
        size: 1.0,
        minRAM: 4,
        downloadUrl: 'https://huggingface.co/LiquidAI/LFM3-VL-2B-GGUF/resolve/7c3b4a43c9023e80bf234fec5e826a3365c8dda8/LFM3-VL-2B-Q4_K_M.gguf',
        filename: 'LFM3-VL-2B-Q4_K_M.gguf',
        sha256: '56dac2e192ff0d9ab8507f4f1aeb4aed0463449bbbefaac79497f041c95f21eb',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // IBM's small hybrid mixture-of-experts (Mamba-2 + MoE, 7B total, ~1B
    // active): a 3.9 GiB file with a 1M-token trained context, Apache-2.0.
    // The permissive long-context pick for small machines. Official GGUF.
    id: 'granite-4-tiny',
    maker: 'IBM',
    quantizedBy: 'IBM',
    contextWindow: 1048576,
    released: '2025-09-16',
    name: 'Granite 4.0 Tiny',
    description: 'IBM\'s small hybrid mixture-of-experts - 7B total, about 1B active per token, with a 1M-token context. Apache-2.0. A fast, permissive everyday model for long documents.',
    category: 'fast',
    recommended: true,
    capabilities: ['chat', 'long-context', 'agentic', 'writing'],
    traits: ['moe'],
    variants: [
      {
        parameterCount: '7B-A1B (MoE)',
        size: 4.2,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/ibm-granite/granite-4.0-h-tiny-GGUF/resolve/a5f3711e9e4b9ad17da7e2ac3e1b51c50acedcfa/granite-4.0-h-tiny-Q4_K_M.gguf',
        filename: 'granite-4.0-h-tiny-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // Alibaba's Qwen4-35B-A3B (2026-12-03): 35B total with about 3B active
    // per token (256 experts, 8 used), state-space layers, text and pictures
    // in, a 1M-token window. Apache 2.0. ggml-org's GGUF in three parts on
    // the `qwen4exp` architecture: it needs llama.cpp v1.1.1 (the chat
    // template, vocabulary and parser came with that release). The file
    // carries a per-layer token table of about 11 GB that the engine reads
    // from the drive on demand, so it is counted neither on the card nor in
    // memory. Pre-flighted and load-checked on v1.1.1 2026-12-08, with the
    // projector. Run on a machine of ours the same day (RTX 4060 Ti 8 GB,
    // 32 GB): it loads and answers with the experts in main memory.
    // Offered from 48 GB (Eric 2026-12-09: only where it is comfortable):
    // on that 32 GB machine the engine held 19.9 GB and free memory fell to
    // 555 MB during replies from memory, at 30 tokens a second throughout.
    id: 'qwen4-35b',
    maker: "Alibaba's Qwen team",
    quantizedBy: 'ggml-org',
    contextWindow: 1048576,
    released: '2026-12-03',
    name: 'Qwen4 35B',
    description: 'Alibaba\'s Qwen4 open model - a 35B mixture-of-experts with about 3B active per token and a 1M-token context, and it reads images with its vision add-on. Comfortable on a 48 GB machine with an 8 GB graphics card, the experts in main memory.',
    category: 'quality',
    recommended: false,
    capabilities: ['chat', 'reasoning', 'analysis', 'multilingual', 'long-context'],
    traits: ['new', 'moe'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      {
        parameterCount: '35B-A3B (MoE)',
        size: 32.9,
        minRAM: 48,
        shards: 3,
        downloadUrl: 'https://huggingface.co/ggml-org/Qwen4-35B-A3B-GGUF/resolve/a13293c9b6e09d4a3d767b3f5cad8e0b8491eb11/Qwen4-35B-A3B-Q4_K_M-00001-of-00003.gguf',
        filename: 'Qwen4-35B-A3B-Q4_K_M-00001-of-00003.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // Thinking Machines Lab's Inkling 2 Mini (2026-11-20): 26B total with
    // about 3.4B active per token (128 experts, 8 used), a "looped" layout
    // whose middle layers run three times, text and pictures in, a 1M-token
    // window. Apache 2.0. Unsloth's GGUFs in the layout mainline llama.cpp
    // reads (`inkling2_loop`): they need llama.cpp v1.1.0. Pre-flighted
    // and load-checked on v1.1.0 2026-12-01, each size, with the projector
    // and with the drafter. Not yet run on a machine of ours: no measured
    // results ship for it, and it is not recommended until some do.
    id: 'inkling-2-mini',
    maker: 'Thinking Machines Lab',
    quantizedBy: 'Unsloth',
    contextWindow: 1048576,
    released: '2026-11-20',
    name: 'Inkling 2 Mini',
    description: 'Thinking Machines Lab\'s open model for personal computers - a 26B mixture-of-experts with about 3.4B active per token, a 1M-token context, and it reads images with its vision add-on. Runs on a 24 GB machine with the experts in main memory.',
    category: 'quality',
    recommended: false,
    capabilities: ['chat', 'reasoning', 'analysis', 'writing', 'long-context'],
    traits: ['new', 'moe'],
    variants: [
      {
        parameterCount: '26B-A3B (MoE)',
        size: 17.6,
        minRAM: 24,
        downloadUrl: 'https://huggingface.co/unsloth/Inkling-2-Mini-GGUF/resolve/19bf97a66719d0165f6f8082a9d59581912a3863/Inkling-2-Mini-UD-Q4_K_XL.gguf',
        filename: 'Inkling-2-Mini-UD-Q4_K_XL.gguf',
        sha256: 'e64276656f072e9b2197a61723667cbdb71da66a716ffd966e572c21088f3cd3',
        quantization: 'UD-Q4_K_XL',
        // Unsloth's DSpark drafter for this model: several drafted tokens
        // verified per pass.
        draft: {
          type: 'draft-dspark',
          filename: 'dspark-Inkling-2-Mini-Q8_0.gguf',
          downloadUrl: 'https://huggingface.co/unsloth/Inkling-2-Mini-GGUF/resolve/19bf97a66719d0165f6f8082a9d59581912a3863/dspark-Inkling-2-Mini-Q8_0.gguf',
          size: 0.5,
          sha256: '3da00cf7c31bbe5662b3c0d373ecf782d74d32ef43990acc158ce60c2add72e0',
        },
      },
      {
        parameterCount: '26B-A3B (MoE)',
        size: 22.9,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/unsloth/Inkling-2-Mini-GGUF/resolve/19bf97a66719d0165f6f8082a9d59581912a3863/Inkling-2-Mini-UD-Q8_K_XL.gguf',
        filename: 'Inkling-2-Mini-UD-Q8_K_XL.gguf',
        sha256: '2da51788d43a17e1f033bec420fa83ba9cb87ac1f0130dc9135a4d2ed2678b68',
        quantization: 'UD-Q8_K_XL',
        draft: {
          type: 'draft-dspark',
          filename: 'dspark-Inkling-2-Mini-Q8_0.gguf',
          downloadUrl: 'https://huggingface.co/unsloth/Inkling-2-Mini-GGUF/resolve/19bf97a66719d0165f6f8082a9d59581912a3863/dspark-Inkling-2-Mini-Q8_0.gguf',
          size: 0.5,
          sha256: '3da00cf7c31bbe5662b3c0d373ecf782d74d32ef43990acc158ce60c2add72e0',
        },
      }
    ]
  },
  {
    // NVIDIA's August 2026 hybrid (Mamba-2 + MoE) reasoning model: 30B total,
    // 3B active, 128 experts, 256K context (1M supported). The newest MoE in
    // its class; llama.cpp's own GGUF (Q4_0). A 32 GB-RAM machine runs it
    // with the experts in main memory. OpenMDW-1.1 (open weights + data).
    id: 'nemotron-3-5',
    maker: 'NVIDIA',
    quantizedBy: 'the llama.cpp team (ggml-org)',
    contextWindow: 262144,
    released: '2026-08-11',
    name: 'Nemotron 3.5 Lightning',
    description: 'NVIDIA\'s newest open reasoning model - a 30B mixture-of-experts with 3B active per token and a 256K context. Strong reasoning, coding, and tool use; runs on a 32 GB machine with the experts in main memory.',
    category: 'quality',
    recommended: true,
    capabilities: ['reasoning', 'agentic', 'coding', 'long-context', 'analysis', 'chat'],
    traits: ['new', 'moe', 'thinking'],
    variants: [
      {
        parameterCount: '30B-A3B (MoE)',
        size: 18.9,
        minRAM: 32,
        // Pinned to the 2026-08-14 upload on purpose: ggml-org re-uploaded
        // this Q4_0 on 08-23 with block 5 marked as 0 KV heads, which every
        // llama.cpp through v0.3.0 reads as a recurrent layer and rejects
        // ("tensor 'blk.5.ssm_in.weight' not found"). The 08-14 file loads.
        downloadUrl: 'https://huggingface.co/ggml-org/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-GGUF/resolve/6058d29faf9df73eb1c1ac7bbcc70023b9ec9d8e/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-Q4_0.gguf',
        filename: 'NVIDIA-Nemotron-3.5-Lightning-30B-A3B-Q4_0.gguf',
        sha256: '61f87e75974e4b535dcdf9aad056541a9514f1dfa4538b463b081d19b7a00e3c',
        quantization: 'Q4_0',
        // NVIDIA's multi-token-prediction head for this model (llama.cpp's
        // own GGUF): several drafted tokens verified per pass.
        draft: {
          type: 'draft-mtp',
          filename: 'mtp-NVIDIA-Nemotron-3.5-Lightning-30B-A3B-Q4_0.gguf',
          downloadUrl: 'https://huggingface.co/ggml-org/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-GGUF/resolve/6058d29faf9df73eb1c1ac7bbcc70023b9ec9d8e/mtp-NVIDIA-Nemotron-3.5-Lightning-30B-A3B-Q4_0.gguf',
          size: 1.2,
          sha256: '19f964207d5236dc88662686f00604a5494974c23fb04dd16a5ad7b2eebbd5b4',
        },
      }
    ]
  },
  {
    // NVIDIA's Nemotron 3.5 Bolt (2026-10-15): the 120B Super VL distilled to
    // 74B total / 9B active (Mamba-2 + Transformer hybrid MoE, 496 experts,
    // 9 used per MoE layer), shipped by NVIDIA at a native 2-bit quantization
    // that fits 24 GB; 256K context; sees images with its projector. NVIDIA's
    // own GGUF and NVIDIA's own LiLiCorr draft (llama.cpp `draft-dflash`, the
    // invocation in NVIDIA's README). Needs llama.cpp v0.7.0 (b11669) -
    // pre-flighted and load-checked on it 2026-10-16. OpenMDW-1.1.
    id: 'nemotron-3-5-bolt',
    maker: 'NVIDIA',
    quantizedBy: 'NVIDIA',
    contextWindow: 262144,
    released: '2026-10-15',
    name: 'Nemotron 3.5 Bolt',
    description: 'NVIDIA\'s edge agent model - a 74B mixture-of-experts with 9B active per token, packed into 22 GB at a native 2-bit quantization, with a 256K context and image understanding. Built for local agents on a 24 GB graphics card, or a 32 GB machine with the experts in main memory.',
    category: 'quality',
    recommended: false,
    capabilities: ['agentic', 'reasoning', 'coding', 'long-context', 'analysis', 'chat'],
    traits: ['new', 'moe', 'thinking'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      {
        parameterCount: '74B-A9B (MoE)',
        size: 22.0,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB-GGUF/resolve/724e3fee41becc4048998e2204748147876ed56b/NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB.gguf',
        filename: 'NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB.gguf',
        sha256: '91d63363e782c8a3d5f4be42816eba8e0d42dd2530bd07a7d0d2dc440599af75',
        quantization: 'IQ2_XXS',
        // NVIDIA's LiLiCorr speculative-decoding draft for this exact file
        // (1.1B, five dense layers): several drafted tokens verified per pass.
        draft: {
          type: 'draft-dflash',
          filename: 'NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB-LiLiCorr.gguf',
          downloadUrl: 'https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB-LiLiCorr-GGUF/resolve/182d2987939e12f458298b5d5f6ef98912f4ad6c/NVIDIA-Nemotron-3.5-Bolt-74B-A9B-24GB-LiLiCorr.gguf',
          size: 1.0,
          sha256: '080e1ea41c9562a7804dbf30c6fbd4d17e216c6b8ff666f88e6edb1816010194',
        },
      }
    ]
  },
  {
    // NVIDIA's Nemotron 3.5 Bolt E4B (2026-10-05): Gemma 4 E4B post-trained
    // by NVIDIA for multi-turn tool use, instruction following and input
    // grounding. Text in, text out (NVIDIA's card lists no image input), 64K
    // context. NVIDIA's own Q4_K_M and its DFlash drafter. The `gemma4`
    // architecture: pre-flighted and load-checked on b11669 2026-11-15 (the
    // model, and the model with its draft). OpenMDW-1.1.
    // NVIDIA put a new file up under the same name on 2026-12-04 (the
    // repository's history replaced by one upload, 416 bytes longer; the
    // earlier revision's link answers 403 since). Pinned to that upload
    // 2026-12-08, load-checked on v1.1.0 and v1.1.1: alone and with its
    // draft. The upload also added a vision projector; NVIDIA's card still
    // lists text input only, so none is offered here.
    id: 'nemotron-3-5-bolt-e4b',
    maker: 'NVIDIA',
    quantizedBy: 'NVIDIA',
    contextWindow: 65536,
    released: '2026-10-05',
    name: 'Nemotron 3.5 Bolt E4B',
    description: 'NVIDIA\'s small assistant model - Gemma 4 E4B further trained by NVIDIA to follow instructions and use tools across many turns. A 5.8 GB file for everyday machines. Text only.',
    category: 'fast',
    recommended: false,
    capabilities: ['chat', 'writing', 'multilingual'],
    traits: ['new'],
    variants: [
      {
        parameterCount: 'E4B',
        size: 5.8,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Bolt-E4B-4GB/resolve/f42033d1f1cbbb6c01610ee05d33644e7a611f49/Nemotron-3.5-Bolt-E4B-Q4_K_M.gguf',
        filename: 'Nemotron-3.5-Bolt-E4B-Q4_K_M.gguf',
        sha256: '813360d24b7a366bd376f6ad479d4064d33c00568a9ca69eee514832f31f6514',
        quantization: 'Q4_K_M',
        // NVIDIA's DFlash drafter for this model: several drafted tokens
        // verified per pass.
        draft: {
          type: 'draft-dflash',
          filename: 'Nemotron-3.5-Bolt-E4B-DFlash-BF16.gguf',
          downloadUrl: 'https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Bolt-E4B-4GB-DFlash/resolve/33b5a2b0bbd9b0ab016f6a7fca4c3e9a60277c36/Nemotron-3.5-Bolt-E4B-DFlash-BF16.gguf',
          size: 0.7,
          sha256: '8103aa42fd31fb661c3fbe8701d04d698ea2c5d09351dc3e8c9da639958de989',
        },
      }
    ]
  },
  {
    // XHToken's Spark-X2.6-4B (2026-10-19): a 4.4B dense model on its own
    // architecture (`spark2_5`: a gate on every attention head, sliding
    // window layers between full ones), post-trained for coding and agent
    // work, 1M context, English and Chinese, Apache 2.0. The maker's own
    // Q4_K_M. Pre-flighted and load-checked on llama.cpp v1.1.0 2026-12-03,
    // on the processor and partly on a 4 GB card: thinking on, off and at
    // low effort, tool calls, answers in a fixed form. Thinking is switched
    // by `enable_thinking`; its template takes an effort of low or high
    // only. No draft: the maker's DSpark drafter does not load in llama.cpp
    // yet. Project work stays at the conservative grade until measured.
    id: 'spark-x2-6',
    maker: 'XHToken',
    quantizedBy: 'XHToken',
    contextWindow: 1048576,
    released: '2026-10-19',
    name: 'Spark-X2.6',
    description: 'XHToken\'s small model for coding and step-by-step work - a 4.4B model that thinks before it answers when a question needs it, with a very long context. A 3.5 GB file for everyday machines. English and Chinese. Text only.',
    category: 'fast',
    recommended: false,
    capabilities: ['chat', 'coding', 'reasoning', 'multilingual', 'long-context'],
    traits: ['new', 'thinking'],
    variants: [
      {
        parameterCount: '4B',
        size: 3.5,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/XHToken/Spark-X2.6-4B-GGUF/resolve/8ebe316282f2dad576398a5316814ae281885015/Spark-X2.6-4B-Q4_K_M.gguf',
        filename: 'Spark-X2.6-4B-Q4_K_M.gguf',
        sha256: '91cb2811aebb47ac916aa619d27d4cdd7f4143106b7917accb8ead4cd7f5cbd9',
        quantization: 'Q4_K_M',
      }
    ]
  },
  {
    // NVIDIA's Nemotron 3.5 Super VL (2026-10-15): 120B total / 12B active
    // hybrid MoE (512 experts, 22 used, one shared), 1M context, images;
    // llama.cpp's own GGUF with NVIDIA's multi-token-prediction head.
    // Workstation class - a big card and 96 GB or more of main memory with
    // the experts in main memory; the fit gate hides it below that. Needs
    // llama.cpp v0.7.0 (b11669) - pre-flighted and load-checked on it
    // 2026-10-16 (model, projector, MTP pair). OpenMDW-1.1.
    id: 'nemotron-3-5-super-vl',
    maker: 'NVIDIA',
    quantizedBy: 'the llama.cpp team (ggml-org)',
    contextWindow: 1048576,
    released: '2026-10-15',
    name: 'Nemotron 3.5 Super VL',
    description: 'NVIDIA\'s flagship open agent model - a 120B mixture-of-experts with 12B active per token, a 1M-token context and image understanding. For a workstation with a big graphics card and 96 GB or more of main memory, experts in main memory.',
    category: 'quality',
    recommended: false,
    capabilities: ['reasoning', 'agentic', 'coding', 'long-context', 'analysis', 'chat'],
    traits: ['new', 'moe', 'thinking'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      {
        parameterCount: '120B-A12B (MoE)',
        size: 71.8,
        minRAM: 96,
        downloadUrl: 'https://huggingface.co/ggml-org/NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-GGUF/resolve/dc20c918fd4db93e917b1eb3be41c3dd92361e08/NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-Q4_0.gguf',
        filename: 'NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-Q4_0.gguf',
        sha256: '1d51968bb20cd34760fb75a1e4a03b6dea247bcb4bf5d6e27b0964a558d7f922',
        quantization: 'Q4_0',
        // NVIDIA's multi-token-prediction head (llama.cpp's own GGUF).
        draft: {
          type: 'draft-mtp',
          filename: 'mtp-NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-Q4_0.gguf',
          downloadUrl: 'https://huggingface.co/ggml-org/NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-GGUF/resolve/dc20c918fd4db93e917b1eb3be41c3dd92361e08/mtp-NVIDIA-Nemotron-3.5-Super-VL-120B-A12B-Q4_0.gguf',
          size: 2.3,
          sha256: 'e0e2da5e6537bd060d79141b39b6348548e0485dba0248fff30aec4346ee1531',
        },
      }
    ]
  },
  {
    // Ant Group's Ling-mini 2.0: 16B total, 1.4B active, MIT, 128K. The
    // mid-size MoE for 24 GB machines (a 9.2 GiB file) between the small
    // MoEs and the 20-35B class. Official GGUF.
    id: 'ling-mini-2',
    maker: 'Ant Group (inclusionAI)',
    quantizedBy: 'inclusionAI',
    contextWindow: 131072,
    released: '2025-09-08',
    name: 'Ling-mini 2.0',
    description: 'Ant Group\'s mid-size mixture-of-experts - 16B total, 1.4B active per token. MIT-licensed, 128K context; a quick all-rounder for 24 GB machines.',
    category: 'balanced',
    recommended: false,
    capabilities: ['chat', 'reasoning', 'coding', 'writing'],
    traits: ['moe'],
    variants: [
      {
        parameterCount: '16B-A1.4B (MoE)',
        size: 9.9,
        minRAM: 24,
        downloadUrl: 'https://huggingface.co/inclusionAI/Ling-mini-2.0-GGUF/resolve/943c45f3228c490cddfb19fe33f14ddf6760332e/Ling-mini-2.0-Q4_K_M.gguf',
        filename: 'Ling-mini-2.0-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // DeepSeek's V4 Flash (2026-07-31 release): 284B total / 13B active, 256
    // experts, 1M context, MIT. Workstation class - the split-memory path
    // with a big card and 128 GB+ of main memory; the fit gate hides it
    // from everything smaller. Ships as sharded GGUFs (Unsloth dynamic
    // quants); the first part is the model, the rest follow by name.
    id: 'deepseek-v4-flash',
    maker: 'DeepSeek',
    quantizedBy: 'Unsloth',
    contextWindow: 1048576,
    released: '2026-07-31',
    name: 'DeepSeek V4 Flash',
    description: 'DeepSeek\'s V4 Flash - a 284B mixture-of-experts with 13B active per token and a 1M-token context. Frontier-class reasoning and coding on a workstation with a big graphics card and 128 GB or more of main memory.',
    category: 'quality',
    recommended: false,
    capabilities: ['reasoning', 'coding', 'math', 'long-context', 'analysis'],
    traits: ['new', 'moe'],
    variants: [
      {
        parameterCount: '284B-A13B (MoE)',
        size: 96.9,
        minRAM: 128,
        shards: 3,
        downloadUrl: 'https://huggingface.co/unsloth/DeepSeek-V4-Flash-0731-GGUF/resolve/109848da2469efe1f1aab9e11acea08a065ccd4f/UD-Q2_K_XL/DeepSeek-V4-Flash-0731-UD-Q2_K_XL-00001-of-00003.gguf',
        filename: 'DeepSeek-V4-Flash-0731-UD-Q2_K_XL-00001-of-00003.gguf',
        quantization: 'UD-Q2_K_XL',
        // Unsloth's DSpark draft for V4 Flash ("up to 2x faster decoding").
        draft: {
          type: 'draft-dspark',
          filename: 'dspark-DeepSeek-V4-Flash-0731-Q8_0.gguf',
          downloadUrl: 'https://huggingface.co/unsloth/DeepSeek-V4-Flash-0731-GGUF/resolve/c888b379ad5e1af411080a931f67f48cbd52c6b8/dspark-DeepSeek-V4-Flash-0731-Q8_0.gguf',
          size: 10.9,
        },
      },
      {
        parameterCount: '284B-A13B (MoE)',
        size: 137.9,
        minRAM: 192,
        shards: 4,
        downloadUrl: 'https://huggingface.co/unsloth/DeepSeek-V4-Flash-0731-GGUF/resolve/109848da2469efe1f1aab9e11acea08a065ccd4f/UD-IQ4_XS/DeepSeek-V4-Flash-0731-UD-IQ4_XS-00001-of-00004.gguf',
        filename: 'DeepSeek-V4-Flash-0731-UD-IQ4_XS-00001-of-00004.gguf',
        quantization: 'UD-IQ4_XS',
        // Unsloth's DSpark draft for V4 Flash ("up to 2x faster decoding").
        draft: {
          type: 'draft-dspark',
          filename: 'dspark-DeepSeek-V4-Flash-0731-Q8_0.gguf',
          downloadUrl: 'https://huggingface.co/unsloth/DeepSeek-V4-Flash-0731-GGUF/resolve/c888b379ad5e1af411080a931f67f48cbd52c6b8/dspark-DeepSeek-V4-Flash-0731-Q8_0.gguf',
          size: 10.9,
        },
      }
    ]
  },
  {
    // Zhipu's GLM-5.2 (2026-06): 753B mixture-of-experts, 256 experts, 1M
    // context, MIT. The biggest thing a very large workstation can run with
    // experts in main memory (384-512 GB); sharded GGUFs (Unsloth).
    id: 'glm-5-2',
    maker: 'Zhipu AI',
    quantizedBy: 'Unsloth',
    contextWindow: 1048576,
    released: '2026-06-16',
    name: 'GLM-5.2',
    description: 'Zhipu\'s GLM-5.2 - a 753B mixture-of-experts with a 1M-token context. For very large workstations: a big graphics card and 384 GB or more of main memory, experts in main memory.',
    category: 'quality',
    recommended: false,
    capabilities: ['reasoning', 'agentic', 'coding', 'math', 'long-context', 'analysis'],
    traits: ['new', 'moe'],
    variants: [
      {
        parameterCount: '753B (MoE)',
        size: 253.9,
        minRAM: 384,
        shards: 7,
        downloadUrl: 'https://huggingface.co/unsloth/GLM-5.2-GGUF/resolve/c3a15488fe3838f80263ddc848bed0350dae3141/UD-Q2_K_XL/GLM-5.2-UD-Q2_K_XL-00001-of-00007.gguf',
        filename: 'GLM-5.2-UD-Q2_K_XL-00001-of-00007.gguf',
        quantization: 'UD-Q2_K_XL'
      },
      {
        parameterCount: '753B (MoE)',
        size: 436.5,
        minRAM: 512,
        shards: 10,
        downloadUrl: 'https://huggingface.co/unsloth/GLM-5.2-GGUF/resolve/0a395becf95f27137be6277aa4dd61c3fa5a3425/UD-Q4_K_S/GLM-5.2-UD-Q4_K_S-00001-of-00010.gguf',
        filename: 'GLM-5.2-UD-Q4_K_S-00001-of-00010.gguf',
        quantization: 'UD-Q4_K_S'
      }
    ]
  },
  {
    id: 'deepseek-r1',
    maker: 'DeepSeek',
    quantizedBy: 'Unsloth',
    derivedFrom: 'R1 reasoning distilled onto a Qwen3 8B base by DeepSeek themselves',
    contextWindow: 131072,
    released: '2025-05-29',
    name: 'DeepSeek R1 0528',
    description: 'Powerful chain-of-thought reasoning. Excels at complex problem solving, math, and logic.',
    category: 'quality',
    recommended: false,
    capabilities: ['reasoning', 'math', 'coding'],
    traits: ['thinking'],
    variants: [
      {
        parameterCount: '8B',
        size: 5.0,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/unsloth/DeepSeek-R1-0528-Qwen3-8B-GGUF/resolve/b58254ad0ca4e44ed43d75ce693118ea3d677d4c/DeepSeek-R1-0528-Qwen3-8B-Q4_K_M.gguf',
        filename: 'DeepSeek-R1-0528-Qwen3-8B-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },

  {
    id: 'devstral-small-2',
    maker: 'Mistral AI',
    quantizedBy: 'Unsloth',
    contextWindow: 393216,
    released: '2025-12-10',
    name: 'Devstral Small 2',
    description: 'Mistral\'s agentic coding model. Tops open models on SWE-bench at its size — purpose-built for software engineering and code agents.',
    category: 'quality',
    recommended: false,
    capabilities: ['coding', 'agentic'],
    traits: ['new'],
    variants: [
      {
        parameterCount: '24B',
        size: 14.3,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/unsloth/Devstral-Small-2-24B-Instruct-2512-GGUF/resolve/c4433c89b76dd28b9a9963d10e7171209d2cc44f/Devstral-Small-2-24B-Instruct-2512-Q4_K_M.gguf',
        filename: 'Devstral-Small-2-24B-Instruct-2512-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'ornith-1',
    maker: 'DeepReinforce',
    derivedFrom: 'Built on Qwen 3.5',
    contextWindow: 262144,
    released: '2026-08-20',
    name: 'Ornith 1.5',
    description: 'DeepReinforce\'s agentic coding model, self-improved with RL - 1.5 extends the loop to generating its own training tasks. State-of-the-art among open coders at its size, purpose-built for terminal coding agents and tool use. The 9B runs on modest machines; the 35B is a mixture-of-experts (3B active per token) that runs fast for its size and adds vision.',
    category: 'quality',
    recommended: false,
    capabilities: ['coding', 'agentic', 'reasoning'],
    traits: ['new', 'thinking'],
    variants: [
      {
        parameterCount: '9B',
        size: 5.6,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/ornith-ai/Ornith-1.5-9B-GGUF/resolve/0d64ca9c7679dac7d7e4ef89ec30318a3741e337/Ornith-1.5-9B-Q4_K_M.gguf',
        filename: 'Ornith-1.5-9B-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-Ornith-1.5-9B-MLX-4bit',
            downloadUrl: 'https://huggingface.co/ornith-ai/Ornith-1.5-9B-MLX-4bit',
            hfRepo: 'ornith-ai/Ornith-1.5-9B-MLX-4bit',
            revision: 'a48173b246ac705be75c05bedf1a0666db522d53',
            sizeGb: 5.1,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '35B-A3B (MoE)',
        size: 21.7,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/ornith-ai/Ornith-1.5-35B-A3B-GGUF/resolve/ca1a0fa530357832ed63c1f98932a04731c2e8c1/Ornith-1.5-35B-Q4_K_M.gguf',
        filename: 'Ornith-1.5-35B-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-Ornith-1.5-35B-A3B-MLX-4bit',
            downloadUrl: 'https://huggingface.co/ornith-ai/Ornith-1.5-35B-A3B-MLX-4bit',
            hfRepo: 'ornith-ai/Ornith-1.5-35B-A3B-MLX-4bit',
            revision: '19504d912fa8fc7622bf6b1de3db5d5d890b1f02',
            sizeGb: 19.5,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'glm-4.7-flash',
    maker: 'Zhipu (Z.ai)',
    quantizedBy: 'Unsloth',
    contextWindow: 202752,
    released: '2026-01-20',
    name: 'GLM-4.7 Flash',
    description: 'Zhipu\'s fast GLM model — a strong all-rounder tuned for agentic coding, reasoning, and tool use. The lighter "Flash" tier of the GLM family; the 30B MoE runs only 3B parameters per token.',
    category: 'quality',
    recommended: false,
    capabilities: ['coding', 'agentic', 'reasoning'],
    traits: ['new', 'moe'],
    variants: [
      {
        parameterCount: '30B-A3B (MoE)',
        size: 18.3,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/unsloth/GLM-4.7-Flash-GGUF/resolve/bc383b21e43b880a69b6a0a3d41f26710c3608f3/GLM-4.7-Flash-Q4_K_M.gguf',
        filename: 'GLM-4.7-Flash-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-GLM-4.7-Flash-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/GLM-4.7-Flash-4bit',
            hfRepo: 'mlx-community/GLM-4.7-Flash-4bit',
            revision: '1454cffb1a21737e162f508e5bc70be9def89276',
            sizeGb: 16.9,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'qwen3-coder',
    maker: "Alibaba's Qwen team",
    quantizedBy: 'Unsloth',
    contextWindow: 262144,
    released: '2025-07-31',
    name: 'Qwen3-Coder',
    description: 'Alibaba\'s agentic coding model — a 30B MoE with only 3B active per token. Tuned for repository-scale work and tool use (Qwen Code, Cline).',
    category: 'quality',
    recommended: false,
    capabilities: ['coding', 'agentic', 'long-context'],
    traits: ['new', 'moe'],
    variants: [
      {
        parameterCount: '30B-A3B (MoE)',
        size: 18.6,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF/resolve/b17cb02dd882d5b6ab62fc777ad2995f19668350/Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf',
        filename: 'Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-Qwen3-Coder-30B-A3B-Instruct-4bit-DWQ',
            downloadUrl: 'https://huggingface.co/mlx-community/Qwen3-Coder-30B-A3B-Instruct-4bit-DWQ',
            hfRepo: 'mlx-community/Qwen3-Coder-30B-A3B-Instruct-4bit-DWQ',
            revision: 'cfcade7221ccd128681961446e5f7906c08cae55',
            sizeGb: 17.2,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },

  // ─── Specialist ────────────────────────────────────────────────────────
  {
    id: 'qwen-3.5-opus-distilled',
    maker: 'Jackrong',
    derivedFrom: 'Qwen 3.5 distilled with Claude Opus reasoning traces',
    community: true,
    contextWindow: 262144,
    released: '2026-03-18',
    name: 'Qwen 3.5 Opus Distilled',
    description: 'Qwen 3.5 distilled from Claude Opus reasoning traces. Enhanced chain-of-thought capabilities.',
    category: 'specialist',
    recommended: false,
    capabilities: ['reasoning', 'agentic', 'coding', 'analysis', 'writing'],
    traits: ['distilled', 'thinking'],
    variants: [
      {
        parameterCount: '4B',
        size: 2.7,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/Jackrong/Qwen3.5-4B-Claude-4.6-Opus-Reasoning-Distilled-v2-GGUF/resolve/5f0772a1e97636bb3d75825559b4a46b49cd93b0/Qwen3.5-4B.Q4_K_M.gguf',
        filename: 'Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '9B',
        size: 5.6,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/Jackrong/Qwen3.5-9B-Claude-4.6-Opus-Reasoning-Distilled-v2-GGUF/resolve/00d9f425b85fa0f3c7ee7b3a766a16bde686a522/Qwen3.5-9B.Q4_K_M.gguf',
        filename: 'Qwen3.5-9B-Opus-Distilled-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '27B',
        size: 16.5,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/Jackrong/Qwen3.5-27B-Claude-4.6-Opus-Reasoning-Distilled-v2-GGUF/resolve/2fc6465288bfa3695eda8fc367e5ccb7e5609f0a/Qwen3.5-27B.Q4_K_M.gguf',
        filename: 'Qwen3.5-27B-Opus-Distilled-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'qwen-3.5-uncensored',
    maker: 'HauhauCS',
    derivedFrom: 'Qwen 3.5 with safety training removed',
    community: true,
    contextWindow: 262144,
    released: '2026-03-05',
    name: 'Qwen 3.5 Uncensored',
    description: 'Qwen 3.5 with safety guardrails removed. No content filtering or refusals.',
    category: 'specialist',
    recommended: false,
    // NOT agentic: this build's template hard-rejects agent-shaped
    // conversations (verified live) - the family name flatters it.
    capabilities: ['writing', 'chat', 'analysis'],
    traits: ['uncensored'],
    variants: [
      {
        parameterCount: '2B',
        size: 1.2,
        minRAM: 4,
        downloadUrl: 'https://huggingface.co/HauhauCS/Qwen3.5-2B-Uncensored-HauhauCS-Aggressive/resolve/cafbddcb9940f38618e2b2ba84149584949379f9/Qwen3.5-2B-Uncensored-HauhauCS-Aggressive-Q4_K_M.gguf',
        filename: 'Qwen3.5-2B-Uncensored-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '4B',
        size: 2.6,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/HauhauCS/Qwen3.5-4B-Uncensored-HauhauCS-Aggressive/resolve/55e05aba5a4e1e2d6c4919753a68941c4ad4cb11/Qwen3.5-4B-Uncensored-HauhauCS-Aggressive-Q4_K_M.gguf',
        filename: 'Qwen3.5-4B-Uncensored-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '9B',
        size: 5.3,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/HauhauCS/Qwen3.5-9B-Uncensored-HauhauCS-Aggressive/resolve/a5ebf434dfbf9646d1bb97a469c1d8f69e4feb2e/Qwen3.5-9B-Uncensored-HauhauCS-Aggressive-Q4_K_M.gguf',
        filename: 'Qwen3.5-9B-Uncensored-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '27B',
        size: 16.0,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/HauhauCS/Qwen3.5-27B-Uncensored-HauhauCS-Aggressive/resolve/6601ca30d45fa62dfa2b74f1460d4feebd83a3b0/Qwen3.5-27B-Uncensored-HauhauCS-Aggressive-Q4_K_M.gguf',
        filename: 'Qwen3.5-27B-Uncensored-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'medgemma',
    maker: 'Google',
    quantizedBy: 'Unsloth',
    contextWindow: 131072,
    released: '2026-01-14',
    name: 'MedGemma',
    description:
      "Google's open medical models - discuss your own health records, lab results, and medical images (X-rays, skin photos, scans) privately on your device. For understanding and preparing questions, not diagnosis.",
    category: 'specialist',
    recommended: false,
    capabilities: ['medical', 'analysis', 'reasoning'],
    traits: ['new'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    license: {
      id: 'hai-def',
      name: 'Health AI Developer Foundations terms',
      url: 'https://developers.google.com/health-ai-developer-foundations/terms',
      notice:
        'HAI-DEF is provided under and subject to the Health AI Developer Foundations Terms of Use.',
      points: [
        'Not for clinical use: no diagnosing or treating patients. Use it to understand your own results and prepare questions for your doctor.',
        'Restricted uses in the Health AI Developer Foundations Prohibited Use Policy apply.',
        'These same terms pass to anyone you share the model with.',
      ],
    },
    variants: [
      {
        parameterCount: '4B (v1.5)',
        size: 2.4,
        minRAM: 8,
        downloadUrl:
          'https://huggingface.co/unsloth/medgemma-1.5-4b-it-GGUF/resolve/f2b0c97fc20d9de0d4dd0d299a098943b8b9a96f/medgemma-1.5-4b-it-Q4_K_M.gguf',
        filename: 'medgemma-1.5-4b-it-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-medgemma-1.5-4b-it-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/medgemma-1.5-4b-it-4bit',
            hfRepo: 'mlx-community/medgemma-1.5-4b-it-4bit',
            revision: '762746b7a72b0b68dd8fa3f9aea5dc3980674d23',
            sizeGb: 3.4,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M',
      },
      {
        parameterCount: '27B',
        size: 15.5,
        minRAM: 32,
        downloadUrl:
          'https://huggingface.co/unsloth/medgemma-27b-it-GGUF/resolve/d61d7bf8e8a3f2e9434424b9e0fb4d721c2e4fd3/medgemma-27b-it-Q4_K_M.gguf',
        filename: 'medgemma-27b-it-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-medgemma-27b-it-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/medgemma-27b-it-4bit',
            hfRepo: 'mlx-community/medgemma-27b-it-4bit',
            revision: 'f57d2d648d28950b1bc7abd6e1b7b06aff0e183a',
            sizeGb: 16.9,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M',
      },
    ],
  },
  {
    // MedGemma 2 (Google, 2026-12-03): Gemma 4 E4B and 26B-A4B with no
    // change to the architecture, trained for medical text and images.
    // ggml-org's conversions, pre-flighted 2026-12-04. The E4B ran the
    // whole matrix on a 4 GB card; the 26B is the Gemma 4 26B layout (128
    // experts, 8 in use) and splits between the card and main memory.
    id: 'medgemma-2',
    maker: 'Google',
    quantizedBy: 'ggml-org',
    contextWindow: 131072,
    released: '2026-12-03',
    name: 'MedGemma 2',
    description:
      "Google's newest open medical models, built on Gemma 4 - discuss your own health records, lab results, and medical images (X-rays, skin photos, scans) privately on your device. For understanding and preparing questions, not diagnosis.",
    category: 'specialist',
    recommended: false,
    capabilities: ['medical', 'analysis', 'reasoning'],
    traits: ['new'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    license: {
      id: 'hai-def',
      name: 'Health AI Developer Foundations terms',
      url: 'https://developers.google.com/health-ai-developer-foundations/terms',
      notice:
        'HAI-DEF is provided under and subject to the Health AI Developer Foundations Terms of Use.',
      points: [
        'Not for clinical use: no diagnosing or treating patients. Use it to understand your own results and prepare questions for your doctor.',
        'Restricted uses in the Health AI Developer Foundations Prohibited Use Policy apply.',
        'These same terms pass to anyone you share the model with.',
      ],
    },
    variants: [
      {
        parameterCount: 'E4B',
        size: 5.65,
        minRAM: 16,
        downloadUrl:
          'https://huggingface.co/ggml-org/medgemma-2-E4B-it-GGUF/resolve/d0468cf62617bbcdb51df0e5b82733c3b9d1fe19/medgemma-2-E4B-it-Q4_K_M.gguf',
        filename: 'medgemma-2-E4B-it-Q4_K_M.gguf',
        sha256: '05504e11c3876b474142ef414604e72b179eb4e826f68887b9be90b7265c470d',
        quantization: 'Q4_K_M',
      },
      {
        parameterCount: '26B-A4B (MoE)',
        size: 17.55,
        minRAM: 32,
        contextWindow: 262144,
        downloadUrl:
          'https://huggingface.co/ggml-org/medgemma-2-26B-A4B-it-GGUF/resolve/bfce49924963e47b2cbe54da9efbd354b8f25635/medgemma-2-26B-A4B-it-Q4_K_M.gguf',
        filename: 'medgemma-2-26B-A4B-it-Q4_K_M.gguf',
        sha256: 'ea0cc30939ea64910a74dcf191fcde9fb4ce84c352d907a05e9f1b95ec7cd17d',
        quantization: 'Q4_K_M',
      },
    ],
  },
  {
    id: 'qwen-3.8-distilled',
    maker: 'empero-ai',
    derivedFrom: 'Distilled from Qwen 3.8',
    community: true,
    contextWindow: 262144,
    released: '2026-08-16',
    name: 'Qwen 3.8 Distilled',
    description: "Empero's full-parameter distillations of the Qwen 3.8 flagship into small, fast sizes - a big knowledge jump over same-size models (the 9B scores near the giants on broad knowledge), with step-by-step reasoning. Text only.",
    category: 'specialist',
    recommended: false,
    capabilities: ['reasoning', 'analysis', 'writing', 'chat'],
    traits: ['new', 'distilled', 'thinking'],
    variants: [
      {
        parameterCount: '2B',
        size: 1.3,
        minRAM: 4,
        downloadUrl: 'https://huggingface.co/empero-ai/Qwen3.8-2B-GGUF/resolve/f4f73582d0b149595450c719b9a7521a03894f9c/Qwen3.8-2B-Q4_K_M.gguf',
        filename: 'Qwen3.8-2B-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '4B',
        size: 2.8,
        minRAM: 8,
        downloadUrl: 'https://huggingface.co/empero-ai/Qwen3.8-4B-GGUF/resolve/391fc7d103e3942a408def3e4f51c2f85d464417/Qwen3.8-4B-Q4_K_M.gguf',
        filename: 'Qwen3.8-4B-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      },
      {
        parameterCount: '9B',
        size: 5.8,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/empero-ai/Qwen3.8-9B-GGUF/resolve/760121cd70bb4c36b2b5ec58eb765e0df5987efe/Qwen3.8-9B-Q4_K_M.gguf',
        filename: 'Qwen3.8-9B-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'qwen-3.8-uncensored',
    maker: 'orcarouter',
    derivedFrom: 'Qwen 3.8 with safety training removed',
    community: true,
    contextWindow: 262144,
    released: '2026-08-16',
    name: 'Qwen 3.8 Uncensored',
    description: "The Qwen 3.8 flagship with refusal behavior substantially reduced (openly documented - reduced, not eliminated). Same frontier coding, math, and reasoning, and it can see images with its vision add-on. For 24GB-class graphics cards.",
    category: 'specialist',
    recommended: false,
    capabilities: ['coding', 'agentic', 'math', 'reasoning', 'multilingual', 'chat'],
    traits: ['new', 'uncensored', 'thinking'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      {
        parameterCount: '27B',
        size: 16.5,
        minRAM: 32,
        downloadUrl: 'https://huggingface.co/JonathanColetti/Qwen3.8-27B-Uncensored-GGUF/resolve/1ba71457350e9d4b792c9fbcad86e3a26971f7fb/Qwen3.8-27B-Uncensored-noMTP-Q4_K_M.gguf',
        filename: 'Qwen3.8-27B-Uncensored-Q4_K_M.gguf',
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    id: 'qwythos-9b',
    maker: 'empero-ai',
    derivedFrom: 'A Qwen 3.5-based merge',
    community: true,
    contextWindow: 1048576,
    released: '2026-07-12',
    name: 'Qwythos 9B',
    description: 'A community Qwen 3.5-based merge — uncensored and multimodal (it can see images you attach), with step-by-step reasoning and tool use. A creative, unfiltered generalist. v2 trains out the repetition loops of the original.',
    category: 'specialist',
    recommended: false,
    capabilities: ['reasoning', 'agentic', 'writing', 'long-context'],
    traits: ['new', 'uncensored', 'thinking'],
    modality: { in: ['text', 'vision'], out: ['text'] },
    variants: [
      {
        parameterCount: '9B',
        size: 5.4,
        minRAM: 16,
        downloadUrl: 'https://huggingface.co/empero-ai/Qwythos-9B-v2-GGUF/resolve/ad91e8216a35ffc6365129d8d89857ba5d051689/Qwythos-9B-v2-Q4_K_M.gguf',
        filename: 'Qwythos-9B-v2-Q4_K_M.gguf',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-08-24.
        artifacts: {
          mlx: {
            filename: 'mlx-Qwythos-9B-v2-OptiQ-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/Qwythos-9B-v2-OptiQ-4bit',
            hfRepo: 'mlx-community/Qwythos-9B-v2-OptiQ-4bit',
            revision: '9c0cbe23617e22620232b2b4cfe2d4bcada2921d',
            sizeGb: 7.1,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // Altworld's everyday-writing tune of Qwen 3.8 27B (2026-09-20):
    // messages, emails, the note you keep rewriting - it gives the text,
    // not a memo. CC BY-NC 4.0, the catalog's first non-commercial model;
    // the license gate says so before the download. Bartowski's GGUF (the
    // quant repo's Apache tag is the quantizer's, not the model's - the
    // license was read on the base repo). Pre-flighted + LOADS on b10809,
    // 2026-09-25. The source carries an MTP head but no draft GGUF exists.
    id: 'hemmingway-1',
    maker: 'Altworld',
    quantizedBy: 'Bartowski',
    derivedFrom: 'Qwen 3.8 27B, trained for everyday writing',
    community: true,
    contextWindow: 262144,
    released: '2026-09-20',
    name: 'Hemmingway 1',
    description:
      'Writes like a person. Built on Qwen 3.8 for the writing you do every day - messages, emails, the awkward note to a colleague - and gives you the text, not three options and a preamble. Free for personal use; business use needs an agreement with Altworld.',
    category: 'quality',
    recommended: false,
    capabilities: ['writing', 'chat', 'long-context'],
    traits: ['new'],
    license: {
      id: 'cc-by-nc-4.0-hemmingway',
      name: 'Creative Commons BY-NC 4.0',
      url: 'https://creativecommons.org/licenses/by-nc/4.0/',
      notice:
        'Hemmingway-1 is free for personal, research and other non-commercial use under CC BY-NC 4.0. Download it, run it, fine-tune it and share it, as long as you credit Hemmingway-1.',
      points: [
        'Personal, research and other non-commercial use only. Using it for paid or business work needs an agreement with Altworld.',
        'Credit Hemmingway-1 when you share it, or anything you build from it.',
        'These same terms pass to anyone you share the model with.',
      ],
    },
    variants: [
      {
        parameterCount: '27B',
        size: 17.4,
        minRAM: 32,
        downloadUrl:
          'https://huggingface.co/bartowski/Altworld_Hemmingway-1-GGUF/resolve/a742c10e5367b8dd94e7e9f42be0041044495639/Altworld_Hemmingway-1-Q4_K_M.gguf',
        filename: 'Hemmingway-1-Q4_K_M.gguf',
        sha256: 'c029ba6cc24bc022a65d00e4d81796ff0bd678e371a36c9a7d1119a0acc7085e',
        // MLX artifact (preview): revision-pinned; verified via the
        // model-addition pre-flight 2026-09-25.
        artifacts: {
          mlx: {
            filename: 'mlx-Hemmingway-1-OptiQ-4bit',
            downloadUrl: 'https://huggingface.co/mlx-community/Hemmingway-1-OptiQ-4bit',
            hfRepo: 'mlx-community/Hemmingway-1-OptiQ-4bit',
            revision: '2394cafca71c3b8cfd0f1e23f1310e2c93e3f4cd',
            sizeGb: 18.7,
            quantization: '4-bit',
          },
        },
        quantization: 'Q4_K_M'
      }
    ]
  },
  {
    // TheDrummer's Skyfall 31B v4.2 (2026-02-13): a creative-writing and
    // roleplay tune of Mistral's Magistral Small (Apache-2.0 base; the
    // GGUF repos carry no license tag - read on the base repo). Built to
    // need no alignment: long, vivid, in-character replies, no refusals.
    // The author's own Q4_K_M ("v4y" in the file name is the author's
    // working name for this release). Mistral v7 Tekken template.
    // Pre-flighted + LOADS on b10809, 2026-09-25.
    id: 'skyfall-31b',
    maker: 'TheDrummer',
    quantizedBy: 'TheDrummer',
    derivedFrom: 'Mistral Magistral Small, tuned for creative writing and roleplay',
    community: true,
    contextWindow: 131072,
    released: '2026-02-13',
    name: 'Skyfall 31B',
    description:
      'A creative-writing and roleplay model built on Mistral\'s Magistral Small. Vivid, in-character storytelling that keeps long scenes and many characters straight. No content filtering or refusals.',
    category: 'specialist',
    recommended: false,
    capabilities: ['writing', 'chat'],
    traits: ['new', 'uncensored'],
    variants: [
      {
        parameterCount: '31B',
        size: 19.0,
        minRAM: 32,
        downloadUrl:
          'https://huggingface.co/TheDrummer/Skyfall-31B-v4.2-GGUF/resolve/05513b60729c07f7e21ba872d3f57215238a9c11/Skyfall-31B-v4y-Q4_K_M.gguf',
        filename: 'Skyfall-31B-v4.2-Q4_K_M.gguf',
        sha256: '08bb044187e85404abefd6311ff6939b393ad87937af29cc7ebd2408469bb5b3',
        quantization: 'Q4_K_M'
      }
    ]
  },
];

// ─── Category metadata for UI ──────────────────────────────────────────────
export const categoryInfo: Record<ModelFamily['category'], { label: string; description: string; order: number }> = {
  fast:       { label: 'Fast & Light',    description: 'Quick responses on any hardware',          order: 0 },
  balanced:   { label: 'Balanced',        description: 'Best all-round performance and quality',   order: 1 },
  quality:    { label: 'High Quality',    description: 'Maximum capability for complex tasks',     order: 2 },
  specialist: { label: 'Specialist',      description: 'Distilled, uncensored, and niche models',  order: 3 },
};

// ─── Capability metadata (the "good for" chips + future routing) ───────────
export const capabilityInfo: Record<Capability, { label: string }> = {
  chat:           { label: 'Chat' },
  coding:         { label: 'Coding' },
  reasoning:      { label: 'Reasoning' },
  writing:        { label: 'Writing' },
  analysis:       { label: 'Analysis' },
  math:           { label: 'Math' },
  medical:        { label: 'Medical' },
  multilingual:   { label: 'Multilingual' },
  'long-context': { label: 'Long context' },
  agentic:        { label: 'Agentic' },
};

// ─── Trait metadata (the few badges that actually carry signal) ────────────
export const traitInfo: Record<Trait, { label: string; color: string; description: string }> = {
  new:        { label: 'New',        color: 'bg-blue-500',   description: 'Recently added to the catalog' },
  thinking:   { label: 'Thinking',   color: 'bg-purple-500', description: 'Reasons step-by-step before answering' },
  uncensored: { label: 'Uncensored', color: 'bg-red-500',    description: 'No content filtering or refusals' },
  moe:        { label: 'MoE',        color: 'bg-amber-500',  description: 'Mixture-of-experts — fast for its size' },
  distilled:  { label: 'Distilled',  color: 'bg-cyan-500',   description: 'Distilled from a larger teacher model' },
};

// ─── Modality metadata (text today; voice / image / video land here later) ─
export const modalityInfo: Record<Modality, { label: string }> = {
  text:   { label: 'Text' },
  vision: { label: 'Vision' },
  voice:  { label: 'Voice' },
  image:  { label: 'Image' },
  video:  { label: 'Video' },
};

const DEFAULT_MODALITY: { in: Modality[]; out: Modality[] } = { in: ['text'], out: ['text'] };

/** A family's modality, defaulting to text→text (most current models). */
/** A model's title with its size: "Qwen 3.8 9B". A family already named
 *  for its one size ("Nemotron 3.5 Bolt E4B") is not given it twice. */
export function variantTitle(familyName: string, size: string): string {
  return familyName.endsWith(` ${size}`) ? familyName : `${familyName} ${size}`;
}

/** Every MLX repo the catalog offers. */
export function offeredMlxRepos(): string[] {
  const repos: string[] = [];
  for (const fam of modelFamilies) {
    for (const v of fam.variants) {
      const repo = v.artifacts?.mlx?.hfRepo;
      if (repo) repos.push(repo);
    }
  }
  return repos;
}

let mlxRetired = false;
/** Once a run: have the app retire any MLX copy the catalog no longer
 *  offers (it is on no page, and it was tried first for its model's
 *  chats). Quiet: a failure changes nothing. */
export async function retireUnlistedMlx(): Promise<void> {
  if (mlxRetired) return;
  mlxRetired = true;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    await invoke('retire_unlisted_mlx', { offered: offeredMlxRepos() });
  } catch { /* nothing to retire, or not this platform */ }
}

export function getModality(family: ModelFamily): { in: Modality[]; out: Modality[] } {
  return family.modality ?? DEFAULT_MODALITY;
}

/**
 * The best variant of a family for this machine, from the graded catalog
 * (`CatalogModes` - Rust's verdict per filename). Null until graded, or
 * when nothing fits.
 */
export function getBestVariantForSystem(family: ModelFamily, modes: CatalogModes | null): ModelVariant | null {
  if (!modes) return null;
  const suitable = family.variants.filter(v => {
    const m = getRunMode(v, modes);
    return m !== null && m !== 'too-big';
  });
  if (suitable.length === 0) return null;

  // Prefer the largest variant that runs on the GPU (fast). On CPU, biggest
  // is NOT best - tokens/sec falls with size - so prefer the largest
  // fast-class (≤5GB) variant and only exceed it when nothing smaller exists.
  const onGpu = suitable.filter(v => getRunMode(v, modes) === 'gpu');
  if (onGpu.length) return onGpu.sort((a, b) => b.size - a.size)[0];
  const fast = suitable.filter(v => v.size <= 5 || getRunMode(v, modes) === 'moe-split');
  if (fast.length) return fast.sort((a, b) => b.size - a.size)[0];
  return suitable.sort((a, b) => a.size - b.size)[0];
}


/**
 * Where a variant would actually run on this machine — grounded in VRAM, not just
 * RAM. GPU if its estimated VRAM need (weights + KV cache + overhead at ~8K
 * context) fits the card; else CPU if it fits RAM (slower); else too big. Mirrors
 * the load-time decision (the conductor uses the exact GGUF-header estimate once a
 * model is downloaded), so the label matches what actually happens.
 */
/** Part i (1-based) of a sharded model, from the first part's name/URL:
 *  `...-00001-of-00003.gguf` -> `...-0000i-of-00003.gguf`. */
export function shardFilename(first: string, i: number): string {
  return first.replace(/-00001-of-(\d{5})\.gguf$/, (_m, n) => `-${String(i).padStart(5, '0')}-of-${n}.gguf`);
}
export function shardUrl(firstUrl: string, i: number): string {
  return shardFilename(firstUrl, i);
}

export type RunMode = 'gpu' | 'cpu' | 'moe-split' | 'too-big';
/** The grader's fit, the same four words the downloaded rows use. */
export type CatalogFit = 'green' | 'split' | 'yellow' | 'red';
/** The grader's verdict per catalog filename (see getRunMode). */
export type CatalogModes = Record<string, { mode: RunMode; fit: CatalogFit; grades?: ModelGrades;
  /** It would have the room a project session starts on (Rust `CatalogGrade.project`). */
  project?: boolean }>;
/** The app's own grades for a model, 0 to 10 (Rust `model_caps_for`): the
 *  same figures Auto routes on. `known` is false for a name the registry
 *  does not hold (middling defaults). */
export interface ModelGrades {
  overall: number; coding: number; reasoning: number; math: number; vision: number; medical: number; agent: number; known: boolean;
  /** The everyday score where models run on this computer (Rust
   *  `everyday::score`): what Auto ranks ordinary questions on. */
  everyday?: number;
  /** Passed the built-in check for keeping memory. */
  keeps?: boolean;
}
export type GradeKey = Exclude<keyof ModelGrades, 'known' | 'everyday' | 'keeps'>;
/** Everyday scores this close are not a difference (Rust `everyday::CLOSE`). */
export const EVERYDAY_CLOSE = 3;
/** The agent grade from which a model is taken to drive project tools
 *  (Rust: the small-coder notice in agent_bridge.rs says so below it). */
export const PROJECT_ABLE = 6;
/** The agent grade from which a model on this computer does the hands-on
 *  steps of a project an online model leads (Rust `router::HANDS_BAR`). */
export const HANDS_ABLE = 8;
export interface CatalogPick { family: ModelFamily; variant: ModelVariant }

/** A mixture-of-experts artifact: its experts (most of the file) can live in
 *  main memory while attention and the KV cache use the graphics card, so it
 *  runs on a card it does not fit in - fast for its size. Read off the
 *  variant's own label ("35B-A3B (MoE)", "20B (3.6B active)"). */
export function isMoeVariant(variant: ModelVariant): boolean {
  const label = variant.parameterCount;
  return /\bMoE\b/i.test(label) || /\bactive\b/i.test(label) || /\d+B-A\d+(\.\d+)?B/i.test(label);
}


/** Human-readable context window, e.g. 262144 → "256K", 1048576 → "1M". */
export function formatContext(tokens: number): string {
  // A round number of thousands, as online providers state theirs (128,000;
  // 500,000; 1,000,000), reads in thousands, so it matches their page. A
  // downloaded model's context is a power of two and reads in units of 1,024.
  if (tokens % 1000 === 0 || tokens % 1024 !== 0) {
    const trim = (n: number) => String(Number(n.toFixed(2)));
    if (tokens >= 1_000_000) return `${trim(tokens / 1_000_000)}M`;
    if (tokens >= 1_000) return `${trim(tokens / 1_000)}K`;
    return String(tokens);
  }
  if (tokens >= 1_048_576) {
    const m = tokens / 1_048_576;
    return `${Number.isInteger(m) ? m : m.toFixed(1)}M`;
  }
  if (tokens >= 1024) return `${Math.round(tokens / 1024)}K`;
  return String(tokens);
}


/**
 * Where a variant would run on this machine, as graded by the app's ONE
 * grader (`grade_catalog` in Rust - the same figures and thresholds the
 * downloaded rows and the router use; the UI never does this arithmetic).
 * `modes` is that verdict keyed by filename; null = not graded yet.
 */
export function getRunMode(variant: ModelVariant, modes: CatalogModes | null): RunMode | null {
  return modes?.[variant.filename]?.mode ?? null;
}

/** The grader's fit for a catalog variant - the badge word the downloaded
 *  rows would show for the same file on this machine. Null until graded. */
export function getCatalogFit(variant: ModelVariant, modes: CatalogModes | null): CatalogFit | null {
  return modes?.[variant.filename]?.fit ?? null;
}

/** Everything the grader needs about every catalog variant, for one
 *  `grade_catalog` call. MoE is read off the variant's own label. */
export function catalogVariantsForGrading(): { key: string; size_gb: number; min_ram_gb: number; is_moe: boolean }[] {
  const out: { key: string; size_gb: number; min_ram_gb: number; is_moe: boolean }[] = [];
  for (const f of modelFamilies) {
    for (const v of f.variants) {
      out.push({ key: v.filename, size_gb: v.size, min_ram_gb: v.minRAM, is_moe: isMoeVariant(v) });
    }
  }
  return out;
}

/**
 * Measured speed, per place a model runs: seconds from a question to the end
 * of a short first reply (about 500 tokens of instructions, the model already
 * loaded) and tokens written per second. Reference computer: Intel Core
 * i7-8750H (6 cores, 2018) with a GeForce GTX 1050 Ti (4 GB), bundled engine
 * b12359, 2026-11-16, two runs each. The order between models is what is
 * used, not the figures themselves: a faster computer is faster for all.
 * A file with no row here has not been measured.
 */
export const MEASURED_SPEED: Record<string, Partial<Record<'cpu' | 'gpu' | 'moe-split', { firstReplyS: number; tps: number }>>> = {
  'Qwen3.8-2B-Q4_K_M.gguf': { cpu: { firstReplyS: 9.9, tps: 11.3 }, gpu: { firstReplyS: 2.2, tps: 47.8 } },
  'gemma-4-E2B-it-Q4_K_M.gguf': { cpu: { firstReplyS: 10.7, tps: 10.3 }, gpu: { firstReplyS: 2.7, tps: 38.9 } },
  'Phi-4-mini-instruct-Q4_K_M.gguf': { cpu: { firstReplyS: 19.6, tps: 5.7 }, gpu: { firstReplyS: 4.7, tps: 26.1 } },
  'Ministral-3-3B-Instruct-2512-Q4_K_M.gguf': { cpu: { firstReplyS: 19.2, tps: 6.7 }, gpu: { firstReplyS: 3.6, tps: 29.2 } },
  'Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf': { cpu: { firstReplyS: 35.4, tps: 5.1 }, gpu: { firstReplyS: 7.6, tps: 23.5 } },
  'LFM2.5-8B-A1B-Q4_K_M.gguf': { cpu: { firstReplyS: 16.4, tps: 12.2 }, 'moe-split': { firstReplyS: 6.1, tps: 26.2 } },
  // Too large for the reference card: the processor figures only.
  'gemma-4-E4B_q4_0-it.gguf': { cpu: { firstReplyS: 29.3, tps: 4.1 } },
  'Nemotron-3.5-Bolt-E4B-Q4_K_M.gguf': { cpu: { firstReplyS: 24.9, tps: 4.0 } },
};

/**
 * Measured answer quality: points of 48 on the truth matrix's question set
 * (`matrix.rs` QUALITY_GOLD, 24 questions, rubric-scored), bundled engine
 * b12359, 2026-11-16. It tells the stronger small models (44 and up) from
 * the weaker (42 and under); it does not order the strong ones among
 * themselves, so only a gap of three points or more counts.
 */
export const MEASURED_QUALITY: Record<string, number> = {
  'Nemotron-3.5-Bolt-E4B-Q4_K_M.gguf': 46,
  'gemma-4-E2B-it-Q4_K_M.gguf': 45,
  'gemma-4-E4B_q4_0-it.gguf': 44,
  'Qwen3.5-4B-Opus-Distilled-Q4_K_M.gguf': 43,
  'Ministral-3-3B-Instruct-2512-Q4_K_M.gguf': 42,
  'Phi-4-mini-instruct-Q4_K_M.gguf': 41,
  'LFM2.5-8B-A1B-Q4_K_M.gguf': 39,
  'Qwen3.8-2B-Q4_K_M.gguf': 38,
};

/** The measured first-reply time of a pick where it would run here, if measured. */
export function measuredFirstReplyS(v: ModelVariant, modes: CatalogModes | null): number | null {
  const m = getRunMode(v, modes);
  return m && m !== 'too-big' ? MEASURED_SPEED[v.filename]?.[m]?.firstReplyS ?? null : null;
}

/** Where a pick runs, as a rank: 2 on the card, 1 quick on the processor
 *  (5 GB and under, or a split model), 0 oversized for the processor. */
export function runClass(v: ModelVariant, modes: CatalogModes | null): 0 | 1 | 2 {
  const m = getRunMode(v, modes);
  return m === 'gpu' ? 2 : m === 'moe-split' || v.size <= 5 ? 1 : 0;
}

/** The grade a pick is ranked on; 0 until the grades have arrived. */
export function gradeOf(v: ModelVariant, modes: CatalogModes | null, grade: GradeKey): number {
  return modes?.[v.filename]?.grades?.[grade] ?? 0;
}

/**
 * One order for every recommendation in the app (the welcome screen, the
 * "Best for you" badge, the "Best for this computer" panel):
 *   1. where it runs: on the card, then quick on the processor, then oversized;
 *   2. the app's own grade for the job asked about (higher wins): file size
 *      and release date are not quality. For general use after the first
 *      launch, the everyday score in its place (what the model did on our
 *      own questions and on answers from memory), close scores counting as
 *      equal;
 *   3. a tie: a family the catalog recommends first; for general use, the
 *      higher score on our own question set where it tells the two apart; at first launch, then the one graded able for project work; an oversized model, the smaller; at first launch, the smaller
 *      model with the quicker measured first reply, then the smaller
 *      download (the wait before the first word); otherwise the given
 *      category order, then the newer release, then the larger file.
 * `preferId` puts one family first when it is a candidate at all.
 */
export function rankPicks(
  picks: CatalogPick[],
  modes: CatalogModes | null,
  grade: GradeKey,
  opts: { firstLaunch?: boolean; preferId?: string; catOrder?: Record<string, number> } = {},
): CatalogPick[] {
  const everyday = grade === 'overall' && !opts.firstLaunch;
  const score = (p: CatalogPick) => modes?.[p.variant.filename]?.grades?.everyday;
  // The best everyday score among the picks that run the same way.
  const top = new Map<number, number>();
  if (everyday) for (const p of picks) {
    const e = score(p), c = runClass(p.variant, modes);
    if (e !== undefined) top.set(c, Math.max(top.get(c) ?? e, e));
  }
  return [...picks].sort((a, b) => {
    if (opts.preferId) {
      const d = (a.family.id === opts.preferId ? 0 : 1) - (b.family.id === opts.preferId ? 0 : 1);
      if (d !== 0) return d;
    }
    const ca = runClass(a.variant, modes), cb = runClass(b.variant, modes);
    if (ca !== cb) return cb - ca;
    const ea = score(a), eb = score(b);
    if (everyday && ea !== undefined && eb !== undefined) {
      // General use, once past the first launch: the order Auto answers
      // ordinary questions by. The models close to the best score of those
      // that run the same way come first, and among them the one that
      // passed the check for keeping memory; the rest go by their score.
      const ta = ea >= (top.get(ca) ?? ea) - EVERYDAY_CLOSE, tb = eb >= (top.get(cb) ?? eb) - EVERYDAY_CLOSE;
      if (ta !== tb) return ta ? -1 : 1;
      if (ta) {
        const ka = modes?.[a.variant.filename]?.grades?.keeps === true, kb = modes?.[b.variant.filename]?.grades?.keeps === true;
        if (ka !== kb) return ka ? -1 : 1;
      } else if (ea !== eb) return eb - ea;
    } else {
      const g = gradeOf(b.variant, modes, grade) - gradeOf(a.variant, modes, grade);
      if (g !== 0) return g;
    }
    if (a.family.recommended !== b.family.recommended) return a.family.recommended ? -1 : 1;
    if (grade === 'overall' && opts.firstLaunch) {
      // Our own question set, where both were run and it tells them apart.
      const qa = MEASURED_QUALITY[a.variant.filename], qb = MEASURED_QUALITY[b.variant.filename];
      if (qa !== undefined && qb !== undefined && Math.abs(qa - qb) >= 3) return qb - qa;
    }
    if (grade === 'overall' && opts.firstLaunch) {
      // Otherwise equal: the one graded able to drive a project's tools
      // (the bar the bridge uses, model_caps::agent_caps >= 6), so the
      // first model a person gets can open a folder where one fits.
      const pa = gradeOf(a.variant, modes, 'agent') >= PROJECT_ABLE, pb = gradeOf(b.variant, modes, 'agent') >= PROJECT_ABLE;
      if (pa !== pb) return pa ? -1 : 1;
    }
    if (opts.firstLaunch) {
      // The quicker first reply, where both were measured (more than a second apart).
      const sa = measuredFirstReplyS(a.variant, modes), sb = measuredFirstReplyS(b.variant, modes);
      if (sa !== null && sb !== null && Math.abs(sa - sb) > 1) return sa - sb;
    }
    if (ca === 0 || opts.firstLaunch) {
      if (a.variant.size !== b.variant.size) return a.variant.size - b.variant.size;
    }
    if (opts.catOrder) {
      const d = (opts.catOrder[a.family.category] ?? 9) - (opts.catOrder[b.family.category] ?? 9);
      if (d !== 0) return d;
    }
    const ar = a.family.released ?? '', br = b.family.released ?? '';
    if (ar !== br) return ar > br ? -1 : 1;
    if (a.variant.size !== b.variant.size) return b.variant.size - a.variant.size;
    return a.family.name.localeCompare(b.family.name);
  });
}

/** Whether a file does agent work where it runs here: graded able to drive
 *  a project's tools, and on the card or a split model (quick enough that
 *  the steps do not crawl). */
export function doesAgentWork(v: ModelVariant, modes: CatalogModes | null, bar = PROJECT_ABLE): boolean {
  const m = getRunMode(v, modes);
  return (m === 'gpu' || m === 'moe-split') && gradeOf(v, modes, 'agent') >= bar;
}

/**
 * The model for agent work offered beside the first model at first launch:
 * of the general families the agent mode drives, each one's best-graded
 * file that runs wholly on the card and is graded able for projects, in
 * the one order (`rankPicks` on the agent grade). Never the first model's
 * own family. Null when nothing qualifies. Room on the disk is the
 * caller's check.
 */
export function agentCompanionPick(firstFamilyId: string, modes: CatalogModes | null): CatalogPick | null {
  if (!modes) return null;
  const picks: CatalogPick[] = [];
  for (const family of modelFamilies) {
    if (family.id === firstFamilyId || family.category === 'specialist' || !family.capabilities.includes('agentic')) continue;
    const variant = family.variants
      .filter((v) => getRunMode(v, modes) === 'gpu' && gradeOf(v, modes, 'agent') >= PROJECT_ABLE)
      .sort((a, b) => gradeOf(b, modes, 'agent') - gradeOf(a, modes, 'agent') || b.size - a.size)[0];
    if (variant) picks.push({ family, variant });
  }
  return rankPicks(picks, modes, 'agent')[0] ?? null;
}

/**
 * The model to offer at a project's door, when nothing on this computer can
 * run the project: the best-graded agent model that is not installed and
 * would have a project's room here. Null when the catalog has none.
 */
export function projectDoorPick(modes: CatalogModes | null, installed: Set<string>): CatalogPick | null {
  if (!modes) return null;
  const picks: CatalogPick[] = [];
  for (const family of modelFamilies) {
    if (family.category === 'specialist' || !family.capabilities.includes('agentic')) continue;
    const variant = family.variants
      .filter((v) => !installed.has(v.filename) && modes[v.filename]?.project === true && gradeOf(v, modes, 'agent') >= PROJECT_ABLE)
      .sort((a, b) => gradeOf(b, modes, 'agent') - gradeOf(a, modes, 'agent') || b.size - a.size)[0];
    if (variant) picks.push({ family, variant });
  }
  return rankPicks(picks, modes, 'agent')[0] ?? null;
}

/** A model to download that is graded above `have` for a project's work and
 *  is quick enough here for it. Null when there is none, or when `have` is
 *  not one we graded: nothing says then that another is better. */
export function betterProjectPick(modes: CatalogModes | null, installed: Set<string>, have: string): CatalogPick | null {
  const pick = projectDoorPick(modes, installed);
  const here = modelFamilies.flatMap((f) => f.variants).find((v) => v.filename.toLowerCase() === have.toLowerCase());
  const grade = here ? gradeOf(here, modes, 'agent') : 0;
  return pick && grade > 0 && gradeOf(pick.variant, modes, 'agent') > grade && doesAgentWork(pick.variant, modes) ? pick : null;
}

/** Each family's best variant for this machine, for the families that have one. */
export function picksFor(families: ModelFamily[], modes: CatalogModes | null): CatalogPick[] {
  return families
    .map((family) => ({ family, variant: getBestVariantForSystem(family, modes) }))
    .filter((p): p is CatalogPick => p.variant !== null);
}

/** One short line that says why a pick was made, for the card. */
export function pickReason(v: ModelVariant, modes: CatalogModes | null, job: string): string {
  if (!modes?.[v.filename]?.grades) return '';
  const c = runClass(v, modes);
  const where = c === 2 ? 'that run on your graphics card' : c === 1 ? 'that run well on this computer' : 'that fit this computer';
  return `Our highest-graded model for ${job}, of those ${where}.`;
}

/**
 * The best model family for this machine at first launch, from the graded
 * catalog: recommended general models, ranked by rankPicks.
 */
export function getBestFamilyForRAM(modes: CatalogModes | null): ModelFamily | undefined {
  if (!modes) return undefined;
  const all = picksFor(modelFamilies, modes);
  const recommended = all.filter((p) => p.family.recommended);
  if (recommended.length === 0) return all[0]?.family;
  return rankPicks(recommended, modes, 'overall', { firstLaunch: true })[0].family;
}

/**
 * Get model family by ID
 */
export function getModelFamilyById(id: string): ModelFamily | undefined {
  return modelFamilies.find(f => f.id === id);
}

/**
 * Not graded too-big. Ungraded (modes still loading) counts as suitable so
 * nothing is dimmed or blocked on a guess.
 */
export function isVariantSuitable(variant: ModelVariant, modes: CatalogModes | null): boolean {
  return getRunMode(variant, modes) !== 'too-big';
}

/**
 * Can this system run ANY variant of the family? Used to sort runnable models
 * first and to power the "show only models I can run" filter.
 */
export function isFamilyRunnable(family: ModelFamily, modes: CatalogModes | null): boolean {
  return family.variants.some(v => isVariantSuitable(v, modes));
}

/**
 * Routing-ready lookup: families that provide a capability, optionally limited
 * to what the graded catalog says this machine can run.
 */
export function getFamiliesByCapability(capability: Capability, modes?: CatalogModes | null): ModelFamily[] {
  return modelFamilies.filter(f =>
    f.capabilities.includes(capability) &&
    (modes === undefined || isFamilyRunnable(f, modes))
  );
}


/**
 * Get model families grouped by category, sorted by category order
 */
export function getModelsByCategory(): { category: ModelFamily['category']; info: typeof categoryInfo[ModelFamily['category']]; families: ModelFamily[] }[] {
  const categories = Object.keys(categoryInfo) as ModelFamily['category'][];
  return categories
    .sort((a, b) => categoryInfo[a].order - categoryInfo[b].order)
    .map(cat => ({
      category: cat,
      info: categoryInfo[cat],
      families: modelFamilies.filter(f => f.category === cat),
    }))
    .filter(group => group.families.length > 0);
}