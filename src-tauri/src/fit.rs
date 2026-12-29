//! VRAM/RAM fit for downloaded models - does a model fit, and how well?
//!
//! Uses the GGUF header (exact layers / GQA kv-heads / head_dim / quant) for the
//! weights + KV-cache size, and the **free** VRAM (after the webview's usage)
//! vs total. Grades each downloaded model GREEN (fits fully on GPU → fast),
//! YELLOW (needs CPU offload → slow), RED (won't run). The router prefers GREEN;
//! the UI can badge each model.

use serde::Serialize;
use tauri::AppHandle;

use crate::gguf::GgufMeta;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Fits fully on the graphics card: full speed.
    Green,
    /// A mixture-of-experts model bigger than the card, running with its
    /// experts in main memory ("GPU + RAM"): fast for its size - a first-class
    /// grade, not a slower one. Routing treats it like green.
    Split,
    /// Runs, slower: on a CPU-only machine a model that is tight in RAM. (On a
    /// GPU machine a dense model that does not fit the card is NOT yellow - it
    /// loads fully on the card or not at all - it is red.)
    Yellow,
    /// Will not run here.
    Red,
}

impl Fit {
    /// Routing tier: higher runs better. Green and Split share the top - both
    /// answer at full usable speed on this machine.
    pub fn tier(self) -> u8 {
        match self {
            Fit::Green | Fit::Split => 2,
            Fit::Yellow => 1,
            Fit::Red => 0,
        }
    }
    /// "Runs comfortably" - what agent work and the vision pairing ask for.
    pub fn is_fast(self) -> bool {
        matches!(self, Fit::Green | Fit::Split)
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct ModelFit {
    pub name: String,
    /// The file's chat template can host agent conversations.
    pub agent_template_ok: bool, // GGUF filename
    pub fit: Fit,
    pub need_gb: f64,
    pub weights_gb: f64,
    pub kv_gb: f64,
    /// Header-derived (exact) - replaces the often-"Unknown" filename guesses.
    pub quant: String,
    pub params_b: f64, // approx, from size_bytes / effective-bpw
    pub n_layers: u64,
    pub context_max: u64,
    /// The context the server would actually start this model with on this
    /// machine right now (choose_ctx) - what "runs at" means in the UI.
    pub context_runtime: u64,
    /// Mixture-of-experts model (the Fine-tune dialog shows the split
    /// slider from this fact, never from the current offload decision).
    pub is_moe: bool,
    /// What the automatics would pick RIGHT NOW for the expert split
    /// (0 = everything fits on the card) - always computed for a MoE with
    /// a VRAM figure, independent of any tuned decision. The dialog's
    /// "Auto (n)" label reads this, never the decision field.
    pub moe_auto_pick: Option<u32>,
    /// This model carries fine-tune overrides on this machine.
    pub tuned: bool,
    /// A mixture-of-experts model bigger than the graphics card that runs
    /// with its experts in main memory (`--cpu-moe`): fits, and fast for its
    /// size - graded yellow with this flag so the UI can say why.
    pub moe_offload: bool,
    /// Under offload: how many layers' experts the loader would pin to the
    /// CPU (`--n-cpu-moe N`); None = all of them (`--cpu-moe`), which is
    /// also the floor when the file's tensor table could not be read.
    pub moe_cpu_layers: Option<u32>,
    /// This machine's measured generation speed for the model (engine
    /// timings, moving average), when it has been used here.
    pub measured_tps: Option<f64>,
    /// Measured on the MLX engine (Apple Silicon), when it has served this
    /// model here - kept apart so the row can show the engine in use.
    pub measured_tps_mlx: Option<f64>,
    /// How long the last load took here (seconds), when known.
    pub load_secs: Option<f64>,
    /// Size of this model's vision projector on disk (GB); 0 = none.
    pub vision_gb: f64,
    /// The grade WITH the projector paired (image turns); None = no projector.
    pub vision_fit: Option<Fit>,
}

/// The grade for an image turn: the text grade plus the projector's
/// footprint. An offloaded MoE keeps its grade (the projector rides on the
/// card beside attention); a dense model is re-graded with the extra.
pub fn vision_grade(text_fit: Fit, need_gb: f64, proj_gb: f64, free_vram_gb: Option<f64>, free_ram_gb: f64) -> Fit {
    match text_fit {
        Fit::Split => Fit::Split,
        Fit::Yellow if free_vram_gb.is_some() => Fit::Yellow,
        _ => grade(need_gb + proj_gb, free_vram_gb, free_ram_gb),
    }
}

/// The context sizes the server can start at (largest first). The top
/// rungs are only ever reached VRAM-gated and clamped to the model's
/// trained context - a 1M-context model on a card that can hold 64K of
/// KV runs at 64K, and a dense model whose KV would not fit stays lower.
const CTX_LADDER: [u64; 6] = [131072, 65536, 32768, 16384, 8192, 4096];

/// The smallest ladder rung that holds `need_tokens` and that this
/// machine can afford for this model - fully on the card (the green
/// bound) or within the card plus a bounded slice of main memory (the
/// same budget the agent floor uses). CPU-only machines size against
/// main memory alone. None = nothing affordable holds it.
pub fn ctx_for_need(
    meta: &GgufMeta,
    size_bytes: u64,
    total_ram_gb: f64,
    free_vram_gb: Option<f64>,
    need_tokens: u64,
) -> Option<u64> {
    let cap = if meta.context_length > 0 { meta.context_length.max(4096) } else { u64::MAX };
    for &c in CTX_LADDER.iter().rev() {
        if c < need_tokens || c > cap {
            continue;
        }
        if rung_affordable(meta, size_bytes, total_ram_gb, free_vram_gb, c) {
            return Some(c);
        }
    }
    None
}

/// Whether this machine affords the model at context `ctx`: on a card, the
/// need fits 90% of free VRAM or spills into main memory; without one, 75%
/// of RAM.
fn rung_affordable(
    meta: &GgufMeta,
    size_bytes: u64,
    total_ram_gb: f64,
    free_vram_gb: Option<f64>,
    ctx: u64,
) -> bool {
    let need = model_need(meta, size_bytes, ctx).2;
    match free_vram_gb {
        Some(vram) => need <= 0.9 * vram || need <= vram + 0.6 * total_ram_gb,
        None => need <= 0.75 * total_ram_gb,
    }
}

/// The largest ladder rung this machine affords for the model - the reading
/// room's ceiling, so a meter can say what the app CAN make room for rather
/// than what happens to be loaded.
pub fn max_ctx(
    meta: &GgufMeta,
    size_bytes: u64,
    total_ram_gb: f64,
    free_vram_gb: Option<f64>,
) -> Option<u64> {
    let cap = if meta.context_length > 0 { meta.context_length.max(4096) } else { u64::MAX };
    CTX_LADDER
        .iter()
        .copied()
        .filter(|&c| c <= cap)
        .find(|&c| rung_affordable(meta, size_bytes, total_ram_gb, free_vram_gb, c))
}

/// The RAM-tier baseline (the sizes that have shipped for months). The
/// thresholds sit BELOW the installed sizes they stand for: the OS reports
/// USABLE memory, so a "32GB" machine reads ~31.8GB and a "12GB" machine
/// ~11.7GB - a >= 32.0 check can never match the hardware it targets.
pub fn ram_tier_ctx(total_ram_gb: f64, small_model: bool) -> u64 {
    if small_model {
        if total_ram_gb >= 11.0 { 32768 } else { 8192 }
    } else if total_ram_gb >= 30.0 {
        16384
    } else if total_ram_gb >= 11.0 {
        8192
    } else {
        4096
    }
}

/// The context the server should run this model at, VRAM-aware.
///
/// The RAM tier is the FLOOR - this function only ever raises it, so no
/// machine regresses below the shipped behavior. On top of that:
/// 1. The largest rung whose weights + KV + overhead fit fully in (90% of)
///    free VRAM - fully-on-GPU stays fast, so take every token it carries.
/// 2. A 16384 agent floor for partial-offload models when free VRAM plus a
///    bounded RAM slice carry it: an agent session needs >8k (its system
///    prompt alone is ~9k), and every KV byte displaces weights from VRAM,
///    so a bigger rung than 16k would slow an already-offloaded model for
///    no agent benefit.
/// Clamped to the model's trained context. CPU-only machines (no usable
/// discrete GPU) keep the RAM tier - there is no second pool to reason about.
pub fn choose_ctx(
    meta: &GgufMeta,
    size_bytes: u64,
    total_ram_gb: f64,
    free_vram_gb: Option<f64>,
) -> u64 {
    let small_model = (size_bytes as f64 / GIB) < 6.0;
    let mut pick = ram_tier_ctx(total_ram_gb, small_model);
    if let Some(vram) = free_vram_gb {
        let need = |ctx: u64| model_need(meta, size_bytes, ctx).2;
        // 1. Largest fully-on-GPU rung (same green bound the fit badge uses).
        for &c in &CTX_LADDER {
            if c > pick && need(c) <= 0.9 * vram {
                pick = c;
                break;
            }
        }
        // 2. Agent floor under partial offload. The RAM slice is bounded:
        //    the OS, the webview, and the conductor need the rest.
        let ram_budget = 0.6 * total_ram_gb;
        if pick < 16384 && need(16384) <= vram + ram_budget {
            pick = 16384;
        }
    }
    // Never start past the model's trained context (floor 4096 regardless -
    // below that nothing useful runs).
    if meta.context_length > 0 {
        pick = pick.min(meta.context_length.max(4096));
    }
    // 3. The card has the last word for DENSE models (fit-truth 09-01: on
    //    a 4 GB card the 32k RAM-tier floor made 2-3 GB models fail to
    //    load - the engine puts the whole cache in graphics memory). Step
    //    down the ladder until the need fits; never below 4096. MoE models
    //    keep their rung - the expert split is their pressure valve.
    if let Some(vram) = free_vram_gb {
        if !meta.is_moe() {
            while pick > 4096 && model_need(meta, size_bytes, pick).2 > 0.9 * vram {
                let lower = CTX_LADDER
                    .iter()
                    .copied()
                    .filter(|&c| c < pick)
                    .max()
                    .unwrap_or(4096);
                pick = lower;
            }
        }
    }
    pick
}

/// The memory a model loaded BESIDE the one in hand must fit in, with
/// nothing counted as about to be freed: what is free right now, and the
/// margin that must stay free after it. On a graphics card: the card's
/// free memory. Otherwise (a computer with no card, an Apple Silicon Mac)
/// the computer's own.
pub fn room_beside_now(figures: &MachineFigures, card_margin_gb: f64, ram_margin_gb: f64) -> (f64, f64) {
    match figures.free_vram_gb {
        Some(free) => (free, card_margin_gb),
        None => (figures.avail_ram_gb, ram_margin_gb),
    }
}

/// The least conversation room a model kept beside another is given.
pub const SECOND_SEAT_FLOOR: u64 = 8192;

/// The conversation room for a model loaded BESIDE the one in hand, so both
/// stay ready: the smallest rung that holds the turn it is loaded for
/// (`turn_tokens`: what the turn sends plus room for the reply), never
/// under the floor and never over what the model would take alone
/// (`alone_ctx`). Most of a small model's footprint is this room, so a
/// model given the room its turn needs fits where one given all it could
/// hold does not.
///
/// None when it cannot be loaded beside: the turn needs more room than the
/// model takes alone, or the model at that room plus `margin_gb` is more
/// than `free_gb`, the memory free right now with the other model loaded
/// (graphics memory on a card, the computer's own memory otherwise). The
/// caller then swaps the models, as it always has.
pub fn second_seat_ctx(meta: &GgufMeta, size_bytes: u64, turn_tokens: u64, alone_ctx: u64, free_gb: f64, margin_gb: f64) -> Option<u64> {
    let want = turn_tokens.max(SECOND_SEAT_FLOOR);
    let top = if meta.context_length > 0 { alone_ctx.min(meta.context_length.max(4096)) } else { alone_ctx };
    if turn_tokens > top {
        return None;
    }
    // The smallest rung that holds it; alone the model takes less than the
    // floor on a small machine, and then that is its room here too.
    let rung = CTX_LADDER.iter().rev().copied().find(|c| *c >= want).unwrap_or(top).min(top);
    (model_need(meta, size_bytes, rung).2 + margin_gb <= free_gb).then_some(rung)
}

/// Memory a model needs: quantized weights (the GGUF file size) + KV-cache at
/// `ctx` (f16) + a fixed compute-buffer overhead.
pub fn model_need(meta: &GgufMeta, size_bytes: u64, ctx: u64) -> (f64, f64, f64) {
    model_need_scaled(meta, size_bytes, ctx, 1.0)
}

/// `model_need` with the KV cache at a fraction of its f16 size (0.5 for
/// the compact q8_0 cache - tuning::kv_scale_for).
pub fn model_need_scaled(meta: &GgufMeta, size_bytes: u64, ctx: u64, kv_scale: f64) -> (f64, f64, f64) {
    // The weights that are held in memory: the file, less a table the
    // engine reads from it on demand.
    let weights_gb = size_bytes.saturating_sub(meta.lazy_table_bytes) as f64 / GIB;
    let eff_ctx = if meta.context_length > 0 {
        ctx.min(meta.context_length)
    } else {
        ctx
    } as f64;
    // KV = 2 (K and V) × layers × kv_heads × head_dim × ctx × 2 bytes (f16).
    // Only layers that carry attention hold a KV cache: hybrid models keep
    // attention on a fraction of their layers, and charging all of them
    // over-counted their context cost several times over (a 1M-context 9B
    // read as unable to afford 64K on an 8 GB card that runs it fine).
    let kv_layers = if meta.n_attn_layers > 0 && meta.n_attn_layers <= meta.n_layers {
        meta.n_attn_layers
    } else {
        meta.n_layers
    };
    // KV cache, per what the header really says (fit-truth audit 09-01):
    // - per-layer head arrays: the SUM over attention layers, not a mean
    //   diluted by recurrent layers' zeros (LFM2 was 4x under);
    // - K and V dims separately when declared (gemma4's V != K);
    // - sliding-window layers pay min(ctx, window), not the full context
    //   (gemma3/4 were ~5x over at 32k); without a pattern array a
    //   declared window is assumed on every attention layer;
    // - hybrid blocks were already excluded from kv_layers by the tensor
    //   walk (fused QKV beside recurrent tensors no longer counts).
    let heads_avg = if meta.kv_heads_sum > 0 && kv_layers > 0 {
        (meta.kv_heads_sum as f64 / kv_layers as f64).max(1.0)
    } else {
        meta.n_kv_heads as f64
    };
    let kd = meta.head_dim() as f64;
    let vd = if meta.value_length > 0 { meta.value_length as f64 } else { kd };
    let kd_swa = if meta.key_length_swa > 0 { meta.key_length_swa as f64 } else { kd };
    let vd_swa = if meta.value_length_swa > 0 { meta.value_length_swa as f64 } else { vd };
    let windowed = meta.sliding_window > 0 && (meta.sliding_window as f64) < eff_ctx;
    let swa_layers = if !windowed {
        0.0
    } else if meta.swa_pattern_read {
        (meta.swa_layers as f64).min(kv_layers as f64)
    } else {
        // A declared window without a pattern array: assume HALF the
        // layers - optimism here made medgemma claim 131k and fail to
        // load (fit-truth 09-01); pessimism only costs context.
        (kv_layers as f64 / 2.0).floor()
    };
    let full_layers = kv_layers as f64 - swa_layers;
    let swa_ctx = (meta.sliding_window as f64).min(eff_ctx);
    let kv_gb = heads_avg
        * (full_layers * (kd + vd) * eff_ctx + swa_layers * (kd_swa + vd_swa) * swa_ctx)
        * 2.0
        / GIB
        * kv_scale;
    let overhead_gb = 0.8;
    // The embedding tables stay in system memory even under full offload -
    // the card never pays for them (fit-truth 09-01: gemma E2B served from
    // 1.94 GB while its file is 2.89 GB; 10-22: its 1.6 GB per-layer table
    // counted on the card graded it "runs slower" on a 4 GB card it fills
    // to 1.7 GB - gguf::is_embedding_table).
    let on_card_weights_gb = (size_bytes.saturating_sub(meta.embd_bytes)) as f64 / GIB;
    (weights_gb, kv_gb, on_card_weights_gb + kv_gb + overhead_gb)
}

/// Does this MoE model call for expert offload? Whenever its full footprint
/// does not fit (90% of) free VRAM - the same bound that makes a model
/// green. Above it, the only alternative is the driver paging VRAM over
/// PCIe (slower than the CPU alone, measured) or an outright OOM.
/// How much of the feed-forward runs on EVERY token. Catalog MoEs sit in
/// the 5-13% range - their experts are cold mass, and parking them in main
/// memory is nearly free. A post-hoc "surgery" MoE can activate most of its
/// width (Whittle-27B: 16-of-64 slivers + a 5120-wide always-on shared
/// expert = 47% of the FFN every token) - then the split ships the bulk of
/// the compute across the bus each step, and the honest grade is "runs
/// slower", not "runs well". None when the header lacks the counts.
pub fn moe_active_fraction(meta: &crate::gguf::GgufMeta) -> Option<f64> {
    if meta.n_experts == 0 || meta.n_experts_used == 0 {
        return None;
    }
    let ff_e = meta.ff_expert_len as f64;
    let ff_s = meta.ff_shared_expert_len as f64;
    if ff_e <= 0.0 {
        return Some(meta.n_experts_used as f64 / meta.n_experts as f64);
    }
    let active = meta.n_experts_used as f64 * ff_e + ff_s;
    let total = meta.n_experts as f64 * ff_e + ff_s;
    Some(active / total)
}

/// Above this active fraction a split stops counting as "runs well".
pub const MOE_HIGH_ACTIVE_FRACTION: f64 = 0.30;

pub fn moe_offload_wanted(need_gb: f64, free_vram_gb: f64) -> bool {
    need_gb > 0.9 * free_vram_gb
}

/// Can this MoE model run with its experts in main memory? The experts are
/// (nearly) the whole file, so the file must fit the RAM budget; attention +
/// KV ride on the card. A 32 GB box carries a 21 GB 35B-A3B; a 16 GB box
/// does not, and the grade says so instead of promising a crawl.
pub fn moe_offload_fits(weights_gb: f64, need_gb: f64, free_vram_gb: f64, ram_budget_gb: f64) -> bool {
    weights_gb <= ram_budget_gb && need_gb <= ram_budget_gb + 0.9 * free_vram_gb
}

/// The RAM an offloaded MoE model can count on: what is free now, or total
/// minus the OS reserve, whichever is larger. The OS makes room for the
/// load (the expert weights are read into pinned memory since 0.8.0; what
/// gives way is caches and idle programs), so a machine that happens to have
/// 18 GB in use this minute is still a 32 GB machine for this purpose
/// (seen live: the 4060 Ti box graded the 35B red while running it at 32
/// tok/s). The reserve mirrors the catalog's: 40% of RAM, 3..7 GB.
pub fn moe_ram_budget_gb(free_ram_gb: f64, total_ram_gb: f64) -> f64 {
    let reserve = (total_ram_gb * 0.4).clamp(3.0, 7.0);
    free_ram_gb.max(total_ram_gb - reserve)
}

/// The VRAM (GiB) an MoE model needs with the experts of its first `n`
/// layers on the CPU: everything that is not an expert tensor, plus the
/// experts of the remaining layers, plus the KV cache and the compute
/// overhead. With n = n_layers only attention/embeddings/KV remain on the
/// card - the `--cpu-moe` footprint.
pub fn moe_need_gb(meta: &GgufMeta, n_cpu_layers: usize, kv_gb: f64) -> f64 {
    let gpu_experts: u64 = meta
        .expert_bytes_per_layer
        .iter()
        .skip(n_cpu_layers)
        .sum();
    // A table the engine reads from the file on demand is on neither side.
    (meta.non_expert_bytes.saturating_sub(meta.lazy_table_bytes) + gpu_experts) as f64 / GIB + kv_gb + 0.8
}

/// Headroom left on the card under expert offload. The bench rule: the
/// best N sat about 1 GiB short of full; every arm that filled the card
/// collapsed below the all-experts-on-CPU floor (driver paging).
pub const MOE_VRAM_HEADROOM_GB: f64 = 1.0;

/// How many layers' experts to pin to the CPU: the SMALLEST n whose
/// footprint leaves the headroom on (pooled) free VRAM. Two answers mean
/// "pin every expert" (`--cpu-moe`) and callers treat them alike on
/// purpose: `None` = the file's expert table could not be read (nothing
/// to model, the floor is the only safe move); `Some(n_layers)` = the
/// table was read and even the all-on-CPU footprint does not fit (the
/// floor is still the least bad move, and the grade says so).
pub fn moe_cpu_layers(meta: &GgufMeta, kv_gb: f64, free_vram_gb: f64) -> Option<usize> {
    moe_cpu_layers_with(meta, kv_gb, free_vram_gb, 0.0)
}

/// Same, with a per-machine correction (GB) learned from real loads: what
/// the estimate over-counted last time is handed back to the budget
/// (positive = put more on the card), what it under-counted is taken off.
pub fn moe_cpu_layers_with(meta: &GgufMeta, kv_gb: f64, free_vram_gb: f64, correction_gb: f64) -> Option<usize> {
    let n_layers = meta.expert_bytes_per_layer.len();
    if n_layers == 0 {
        return None;
    }
    let budget = free_vram_gb - MOE_VRAM_HEADROOM_GB + correction_gb;
    (0..=n_layers).find(|&n| moe_need_gb(meta, n, kv_gb) <= budget).or(Some(n_layers))
}

/// The budget correction from one measured load: predicted minus actual
/// footprint on the card, bounded so a single odd reading cannot swing the
/// split wildly (-1.0 .. +1.5 GB), and never trusted past half the headroom
/// in the risky direction.
pub fn moe_budget_correction_gb(predicted_gb: f64, actual_gb: f64) -> f64 {
    if !(predicted_gb.is_finite() && actual_gb.is_finite()) || actual_gb <= 0.0 {
        return 0.0;
    }
    (predicted_gb - actual_gb).clamp(-1.0, 1.5)
}

/// Grade fit. GPU: GREEN fits in (90% of) free VRAM, else RED - a dense
/// model loads fully on the card or not at all (the app does not partially
/// offload dense models: the field outcome is "too large", or on Windows a
/// driver-paged crawl slower than the CPU). The GPU + RAM split for MoE
/// models is graded separately by `assess` (Fit::Split). CPU-only
/// (`free_vram_gb` = None): GREEN if it comfortably fits RAM, YELLOW if
/// tight, else RED.
pub fn grade(need_gb: f64, free_vram_gb: Option<f64>, free_ram_gb: f64) -> Fit {
    match free_vram_gb {
        Some(vram) => {
            if need_gb <= 0.9 * vram {
                Fit::Green
            } else {
                Fit::Red
            }
        }
        None => {
            // A rounding margin on the line: the Air's Phi-4 Mini sat at
            // 3.65 against a 3.64 budget and graded "runs slower" while
            // running at 28 tok/s (beta.12 field report).
            if need_gb <= 0.7 * free_ram_gb + 0.1 {
                Fit::Green
            } else if need_gb <= free_ram_gb {
                Fit::Yellow
            } else {
                Fit::Red
            }
        }
    }
}

/// What a dense model is graded on against the card: the estimate, or
/// what its last load on this card measured when that is less. The
/// estimate runs high for some models (one measured 3.2 GB against an
/// estimate of 3.7, and was graded too large for a 4 GB card it ran on in
/// full). The measured figure is taken only where the estimate itself is
/// within the card: a load larger than the card can measure no more than
/// the card holds, and that is not evidence that it fits.
pub fn card_need_gb(estimate_gb: f64, measured_gb: Option<f64>, vram_gb: f64) -> f64 {
    match measured_gb {
        Some(m) if m > 0.1 && m < estimate_gb && estimate_gb <= vram_gb => m,
        _ => estimate_gb,
    }
}

/// What a model occupies on disk: every shard of a sharded file, not just
/// the first (the engine loads the set; the first part alone under-counts
/// a 35B by two thirds). Missing shards count zero - the inventory marks
/// such a set unusable anyway.
pub fn model_bytes_on_disk(path: &std::path::Path, meta: &GgufMeta) -> u64 {
    if meta.split_count > 1 {
        crate::gguf::shard_paths(path, meta.split_count)
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum()
    } else {
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }
}

/// The machine as every grader must see it - ONE source, so the fit
/// badges, the router, the catalog cards and the truth matrix cannot
/// disagree about the hardware. `avail_ram_gb` is what the OS would hand
/// a new allocation NOW (vm_stat on macOS - strict free pages sit near
/// zero on any settled Mac and graded an 8 GB Air's 2.3 GB models "Too
/// large" while they loaded and ran at 29 tok/s); `free_vram_gb` is the
/// discrete cards' pooled free memory, None on CPU-only, integrated and
/// Apple unified memory (those grade against RAM).
#[derive(Clone, Copy, Debug)]
pub struct MachineFigures {
    pub total_ram_gb: f64,
    pub avail_ram_gb: f64,
    pub free_vram_gb: Option<f64>,
}

impl MachineFigures {
    /// From a free-VRAM reading the caller already holds (the matrix
    /// probes the engine binary directly; tests pass what they measured).
    pub fn with_vram(free_vram_gb: Option<f64>) -> Self {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        Self {
            total_ram_gb: sys.total_memory() as f64 / GIB,
            avail_ram_gb: crate::llm::grading_memory_bytes() as f64 / GIB,
            free_vram_gb,
        }
    }
}

/// The app's own reading: cached free VRAM through the engine the app
/// would chat with, honoring GPU safe mode and the device verdict.
pub async fn machine_figures(app: &AppHandle) -> MachineFigures {
    let free_vram_gb = crate::llm::available_vram_mib(app)
        .await
        .map(|mib| mib as f64 / 1024.0);
    MachineFigures::with_vram(free_vram_gb)
}

/// Hand the incumbent's footprint back to the free figures candidates are
/// graded against ("as if the slot were free"): what it holds on the card
/// to the card figure, what it holds in MAIN memory to the RAM figure. The
/// two are separate: a split MoE holds both; a processor load holds RAM
/// only; on a machine with no card budget the card share, if any was
/// estimated, is RAM too. A credit never lifts a figure past the total it
/// belongs to (a tester's Mac read "free 18.6 of 16.0 GB": the credit was
/// added to a free figure the mapped load had not lowered).
pub(crate) fn reclaim_adjust(
    free_vram_gb: Option<f64>,
    free_ram_gb: f64,
    total_ram_gb: f64,
    incumbent_vram_gb: f64,
    incumbent_ram_gb: f64,
) -> (Option<f64>, f64) {
    let (vram, ram_credit) = match free_vram_gb {
        Some(free) => (Some(free + incumbent_vram_gb.max(0.0)), incumbent_ram_gb.max(0.0)),
        // No card figure (a Mac, a processor machine): the model's whole
        // footprint is in main memory, so hand back ONE figure for it -
        // the larger of the estimate and the measured record, never their
        // sum (an 8 GB Mac read "free RAM 8.0 of 8.0" from 4.1 + 3.7 + 0.8,
        // 2026-09-24).
        None => (None, incumbent_vram_gb.max(incumbent_ram_gb).max(0.0)),
    };
    let ram = if total_ram_gb > 0.0 { (free_ram_gb + ram_credit).min(total_ram_gb) } else { free_ram_gb + ram_credit };
    (vram, ram)
}

/// A free-memory figure for the card, held to the card's size when that is
/// known.
pub(crate) fn cap_at_card(free_vram_gb: Option<f64>, card_total_gb: Option<f64>) -> Option<f64> {
    match (free_vram_gb, card_total_gb) {
        (Some(free), Some(total)) if total > 0.0 => Some(free.min(total)),
        (free, _) => free,
    }
}

fn models_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    // The single chokepoint - honors the user's chosen storage location.
    crate::llm::get_models_dir(app).ok()
}

/// The machine figures every grader reads, with the loaded model's
/// footprint handed back ("as if the chat slot were free") - the same
/// numbers for the downloaded rows, the catalog cards and the router.
pub async fn figures_slot_free(app: &AppHandle, dir: &std::path::Path) -> MachineFigures {
    let figures = machine_figures(app).await;
    let total_ram_gb = figures.total_ram_gb;
    let free_ram_gb = figures.avail_ram_gb;
    let free_vram_gb = figures.free_vram_gb;

    // Grade every candidate AS IF the chat slot were free. Loading any
    // candidate evicts the incumbent (loaded or mid-load), yet the free
    // figures above still include the incumbent's own footprint - so a
    // green model demotes ITSELF once loaded (its usage ate the free VRAM
    // it is graded against), every rival grades a tier too low, and the
    // tier-first balanced ordering stops discriminating (then raw
    // capability decides, which the biggest model always wins). Hand the
    // incumbent's estimated footprint back before grading. The estimate
    // can exceed the incumbent's true VRAM share when it is partially
    // offloaded - erring green is safe (the loader and the session
    // too-big memo still guard reality); erring yellow is this bug.
    let (incumbent, vision_paired, running_ctx) = {
        let st = tauri::Manager::state::<crate::llm::LLMState>(app);
        let loading = st.first().loading_model.lock().await.clone();
        let current = st.first().current_model.lock().await.clone();
        let paired = st.first().current_mmproj.lock().await.is_some();
        // Nothing to hand back when no server holds the card (the matrix
        // stops it before grading; a phantom reclaim of a 21 GB MoE's full
        // need graded an 18 GB model Green on a 7 GB card - Windows beta.18).
        let running = *st.first().is_server_running.lock().await;
        // The context the running server actually holds. Re-sizing the
        // incumbent from the figure it has itself reduced gave it a smaller
        // context, no calibration match, and a credit of 2.9 GB for a model
        // measured at 5.5 (Windows beta.4 headroom leg: Ornith graded Red
        // at 4096, loaded at 32768).
        let running_ctx: Option<u64> = if running && loading.is_none() {
            Some(crate::llm::current_ctx_size() as u64).filter(|&c| c > 0)
        } else {
            None
        };
        let incumbent = if running || loading.is_some() {
            loading.or(current).filter(|c| !c.starts_with("online:"))
        } else {
            None
        };
        (incumbent, paired, running_ctx)
    };
    // A bench server the app itself started (tune arm, matrix leg) holds
    // the card just like the chat model does - hand its footprint back the
    // same way, at the context it runs. Otherwise every grade taken during
    // a tune reads an empty card that is full.
    let maintenance = if incumbent.is_none() { crate::tuning::maintenance_load() } else { None };
    let ctx_override: Option<u64> = maintenance.as_ref().map(|(_, c)| *c);
    let incumbent = incumbent.or(maintenance.map(|(n, _)| n));
    // The measured truth beats the estimate here too: a split-loaded MoE
    // occupies far less of the card than its full need (LFM: est ~5.7,
    // measured ~3.1) - crediting the estimate back inflated every grade,
    // every "runs at", and the Auto split label (fit-truth 09-01, round
    // 4). The calibration file holds what the last healthy load actually
    // took; use it when it exists.
    let incumbent_name = incumbent.clone();
    let reclaim_gb = incumbent
        .and_then(|name| {
            let path = dir.join(&name);
            let meta = crate::gguf::read_meta(&path).ok()?;
            let size = model_bytes_on_disk(&path, &meta);
            // The incumbent runs at ITS context - a fine-tune pin included -
            // so the footprint handed back is the one it actually holds.
            let ctx = match (ctx_override, running_ctx) {
                (Some(c), _) => c as _,
                (None, Some(c)) => c,
                (None, None) => pinned_or_chosen_ctx(app, &name, &meta, size, total_ram_gb, free_vram_gb),
            };
            // The measured footprint of the last healthy load at this shape
            // (context, cache mode) beats every estimate below.
            let kv_q8 = crate::tuning::kv_choice(app, &name).q8;
            if let Some(measured) = crate::llm::load_calibration_read(app, &name)
                .filter(|c| c.matches(ctx, kv_q8) && c.actual_gb > 0.1)
                .map(|c| c.actual_gb)
            {
                return Some(measured);
            }
            let (_, kv, full_need) = model_need_scaled(&meta, size, ctx, crate::tuning::kv_scale_for(app, &name));
            // A split MoE holds only attention + the on-card experts; crediting
            // its FULL need back inflated every other grade. Without a
            // calibration record, hand back the on-card share of the split
            // the loader would have chosen.
            let mut need = match free_vram_gb {
                Some(vram) if meta.is_moe() && moe_offload_wanted(full_need, vram) => {
                    let n = moe_cpu_layers(&meta, kv, vram).unwrap_or(meta.expert_bytes_per_layer.len());
                    moe_need_gb(&meta, n, kv).min(full_need)
                }
                _ => full_need,
            };
            // The projector is on the card only when the server paired it.
            if vision_paired {
                if let Some(proj) = crate::llm::find_projector_for(&dir, &name) {
                    if let Ok(pm) = std::fs::metadata(&proj) {
                        need += pm.len() as f64 / GIB;
                    }
                }
            }
            Some(need)
        })
        .unwrap_or(0.0);
    // What the incumbent holds in MAIN memory: the measured record of its
    // last load whose weights lived there (a processor or split load, or
    // any load on a Mac). Nothing to hand back when there is no record - a
    // full card load holds no weights in RAM worth crediting.
    let reclaim_ram_gb = incumbent_name
        .as_deref()
        .and_then(|name| crate::llm::load_calibration_read(app, &crate::llm::processor_record_key(name)))
        .filter(|c| c.actual_gb > 0.1)
        .map(|c| c.actual_gb)
        .unwrap_or(0.0);
    // A model kept ready beside the incumbent gives way before anything
    // else: what its engine holds is handed back too.
    let (beside_vram_gb, beside_ram_gb) = crate::llm::second_seat_holds_gb();
    let reclaim_gb = reclaim_gb + beside_vram_gb;
    let reclaim_ram_gb = reclaim_ram_gb + beside_ram_gb;
    let raw_vram = free_vram_gb;
    let raw_ram = free_ram_gb;
    let (free_vram_gb, free_ram_gb) = reclaim_adjust(free_vram_gb, free_ram_gb, total_ram_gb, reclaim_gb, reclaim_ram_gb);
    // The card figure has a total too: where the driver's free reading did
    // not fall when the model loaded, the credit read 7.3 GB free on a 4 GB
    // card and a 5 GB model graded as fitting it (12-28).
    let free_vram_gb = cap_at_card(free_vram_gb, crate::llm::card_total_gb());
    // The figures every grade on the page came from - so a grade that
    // flips between two visits can be explained from the log.
    log::info!(
        "[fit] figures: free VRAM {} GB ({}){}, free RAM {:.1} of {:.1} GB",
        raw_vram.map(|v| format!("{v:.1}")).unwrap_or_else(|| "none".into()),
        crate::llm::vram_figure_source(),
        if reclaim_gb > 0.0 {
            format!(" + {:.1} credited for {}", reclaim_gb, incumbent_name.as_deref().unwrap_or("the running model"))
        } else {
            String::new()
        },
        free_ram_gb,
        total_ram_gb
    );
    if reclaim_ram_gb > 0.0 {
        let applied = (free_ram_gb - raw_ram).max(0.0);
        log::info!("[fit] free RAM {raw_ram:.1} + {applied:.1} credited for what the running model holds in main memory ({reclaim_ram_gb:.1} measured) = {free_ram_gb:.1} of {total_ram_gb:.1} GB");
    }
    MachineFigures { total_ram_gb, avail_ram_gb: free_ram_gb, free_vram_gb }
}

/// A catalog entry before download: no header to read, so the footprint
/// is a stand-in - the file plus the KV cache and compute overhead at
/// everyday context. The exact header estimate takes over once the file
/// is on disk (assess); the grade thresholds are the same either way.
pub fn estimate_need_gb(size_gb: f64) -> f64 {
    size_gb * 1.05 + 0.85
}

#[derive(serde::Deserialize, Clone, Debug)]
pub struct CatalogVariantIn {
    /// The variant's filename - the key the UI maps the answer back by.
    pub key: String,
    pub size_gb: f64,
    pub min_ram_gb: f64,
    pub is_moe: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct CatalogGrade {
    pub key: String,
    /// Where it would run: "gpu" | "moe-split" | "cpu" | "too-big".
    pub mode: String,
    pub fit: Fit,
    /// The app's grades for it, bounded by its size as Auto bounds them:
    /// what every recommendation ranks on.
    pub grades: crate::model_caps::CapsRow,
    /// It would have the room a project session starts on (a larger window
    /// than everyday chat), by the same stand-in footprint: what the offer
    /// at a project's door reads before it names a model to download.
    pub project: bool,
}

/// What a project's starting window adds to the stand-in footprint of a
/// catalog entry, in GB: the stand-in is sized for everyday context, and a
/// session needs `agent_bridge::AGENT_FLOOR` tokens before the question.
pub const PROJECT_ROOM_EXTRA_GB: f64 = 0.25;

/// One rule for a not-yet-downloaded model, from the same figures and
/// thresholds `grade` applies to downloaded ones. With a discrete card a
/// dense model runs on it or not at all; a mixture-of-experts file too big
/// for the card runs with its experts in main memory when RAM carries it.
/// Without a card (CPU, integrated, Apple unified memory) RAM decides:
/// "gpu" on Apple Silicon means Metal in shared memory - fast - and
/// `unified` names that case so the copy can too.
pub fn grade_catalog_variant(v: &CatalogVariantIn, f: &MachineFigures, unified: bool, place: &str) -> CatalogGrade {
    let need = estimate_need_gb(v.size_gb);
    let (mode, fit) = match f.free_vram_gb {
        Some(vram) => {
            let g = grade(need, Some(vram), f.avail_ram_gb);
            if g == Fit::Green && v.min_ram_gb <= f.total_ram_gb {
                ("gpu", Fit::Green)
            } else if v.is_moe
                && moe_offload_fits(v.size_gb, need, vram, moe_ram_budget_gb(f.avail_ram_gb, f.total_ram_gb))
            {
                ("moe-split", Fit::Split)
            } else {
                ("too-big", Fit::Red)
            }
        }
        None => {
            if v.min_ram_gb > f.total_ram_gb {
                ("too-big", Fit::Red)
            } else {
                match grade(need, None, f.avail_ram_gb) {
                    Fit::Green => (if unified { "gpu" } else { "cpu" }, Fit::Green),
                    Fit::Yellow => ("cpu", Fit::Yellow),
                    _ => ("too-big", Fit::Red),
                }
            }
        }
    };
    // Room for a project: wholly on the card (or in unified memory) with
    // the larger window counted. A split model is left out, as at the
    // welcome step: it runs, slower, and is not what a download is offered
    // for at a project's door.
    let project = mode == "gpu" && grade(need + PROJECT_ROOM_EXTRA_GB, f.free_vram_gb, f.avail_ram_gb) == Fit::Green;
    CatalogGrade { key: v.key.clone(), mode: mode.to_string(), fit, grades: crate::model_caps::catalog_grades(&v.key, v.size_gb, place), project }
}

/// Apple Silicon runs models in unified memory through Metal: no discrete
/// card, but not a processor-only machine either.
pub fn unified_memory_gpu() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

/// Grade catalog entries for the UI - the cards, the pickers and the
/// welcome recommendation read this, never their own arithmetic.
#[tauri::command]
pub async fn grade_catalog(app: AppHandle, variants: Vec<CatalogVariantIn>) -> Result<Vec<CatalogGrade>, String> {
    let dir = models_dir(&app).unwrap_or_else(std::env::temp_dir);
    let mut figures = figures_slot_free(&app, &dir).await;
    if let Some(gb) = crate::llm::pretend_vram_gb() {
        figures.free_vram_gb = Some(gb);
    }
    if let Some(gb) = crate::llm::pretend_ram_gb() {
        figures.total_ram_gb = gb;
        figures.avail_ram_gb = gb * 0.85;
    }
    let unified = unified_memory_gpu() && figures.free_vram_gb.is_none();
    let place = crate::memory_answers::place_here(&app).await;
    Ok(variants.iter().map(|v| grade_catalog_variant(v, &figures, unified, place)).collect())
}

/// The context a model runs at here: its fine-tune pin (clamped to the
/// trained window) or the automatic sizing - one rule for the grade, the
/// reclaim and the "runs at" line.
pub(crate) fn pinned_or_chosen_ctx(
    app: &AppHandle,
    name: &str,
    meta: &GgufMeta,
    size_bytes: u64,
    total_ram_gb: f64,
    free_vram_gb: Option<f64>,
) -> u64 {
    crate::tuning::get(app, name)
        .context
        .map(|c| if meta.context_length > 0 { c.clamp(4096, meta.context_length.max(4096)) } else { c.max(4096) })
        .unwrap_or_else(|| choose_ctx(meta, size_bytes, total_ram_gb, free_vram_gb))
}

/// The grade for a user-pinned expert split of `tuned_n` layers on the
/// CPU, under the same headroom (and learned correction) the loader's
/// picker uses. An unreadable tensor table cannot model a split at all:
/// the loader pins every expert (`--cpu-moe`) and the honest grade is
/// "runs, slower" with the pick unknown - never a phantom 1-layer split.
pub fn tuned_split_fit(
    meta: &GgufMeta,
    tuned_n: u32,
    kv_gb: f64,
    free_vram_gb: f64,
    correction_gb: f64,
) -> (Fit, Option<u32>) {
    let n_layers = meta.expert_bytes_per_layer.len();
    if n_layers == 0 {
        return (Fit::Yellow, None);
    }
    let n = (tuned_n as usize).min(n_layers);
    let on_card = moe_need_gb(meta, n, kv_gb);
    let fit = if on_card <= free_vram_gb - MOE_VRAM_HEADROOM_GB + correction_gb { Fit::Split } else { Fit::Yellow };
    (fit, Some(n as u32))
}

/// Assess every downloaded model. Reuses free-VRAM (cached) + system RAM.
/// Assess every downloaded model - memoized for a few seconds. A burst of
/// routing decisions (the matrix leg: 1,350 in a row; a chat turn that
/// consults it twice) reads the disk once instead of per call: on Windows
/// the per-call file opens (tune records, stats, calibration, the folder
/// scan for projectors) cost 0.7 s a decision (beta.18 matrix).
/// Milliseconds spent in uncached assessments (matrix routing leg report).
pub(crate) static ASSESS_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static ASSESS_MEMO: std::sync::Mutex<Option<(std::time::Instant, Vec<ModelFit>)>> = std::sync::Mutex::new(None);

/// `assess` with the memo bypassed - for checks that compare the grade
/// before and after a load a few seconds apart.
pub async fn assess_fresh(app: &AppHandle) -> Vec<ModelFit> {
    if let Ok(mut g) = ASSESS_MEMO.lock() {
        *g = None;
    }
    assess(app).await
}

/// Forget the memoized grades (a leg that changed the card and wants the
/// grade of THIS moment, not one taken up to three seconds ago mid-load).
pub fn forget_assess() {
    if let Ok(mut g) = ASSESS_MEMO.lock() {
        *g = None;
    }
}

/// Drop the kept assessment: what it was worked out from has changed (a
/// model's fine-tune setting). Without this a Save within the three seconds
/// an assessment is kept for left the model's row saying what it said
/// before.
pub(crate) fn forget_assessment() {
    if let Ok(mut g) = ASSESS_MEMO.lock() {
        *g = None;
    }
}

pub async fn assess(app: &AppHandle) -> Vec<ModelFit> {
    let memo = &ASSESS_MEMO;
    const TTL: std::time::Duration = std::time::Duration::from_secs(3);
    if let Ok(g) = memo.lock() {
        if let Some((at, list)) = g.as_ref() {
            if at.elapsed() < TTL {
                return list.clone();
            }
        }
    }
    let t0 = std::time::Instant::now();
    let list = assess_uncached(app).await;
    ASSESS_MS.fetch_add(t0.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut g) = memo.lock() {
        *g = Some((std::time::Instant::now(), list.clone()));
    }
    list
}

async fn assess_uncached(app: &AppHandle) -> Vec<ModelFit> {
    let models = crate::llm::list_local_models(app.clone()).await.unwrap_or_default();
    let dir = match models_dir(app) {
        Some(d) => d,
        None => return vec![],
    };

    let figures = figures_slot_free(app, &dir).await;
    let total_ram_gb = figures.total_ram_gb;
    let free_ram_gb = figures.avail_ram_gb;
    let free_vram_gb = figures.free_vram_gb;

    let stats = crate::model_stats::read_all(app);
    let projectors = crate::llm::projector_map(&dir);
    let mut out = Vec::new();
    for m in models {
        let path = dir.join(&m.name);
        let Ok(meta) = crate::gguf::read_meta(&path) else {
            continue; // skip unreadable files
        };
        if meta.is_embedding() {
            continue; // bge etc. - not a chat model; never a routing candidate
        }
        // Grade at the context the server would actually start this model
        // with - per model, since choose_ctx is VRAM- and size-aware.
        // A fine-tune pin replaces the sizing here too, so the grade, the
        // router and the "runs at" line all tell the same story.
        let ctx = pinned_or_chosen_ctx(app, &m.name, &meta, m.size_bytes, total_ram_gb, free_vram_gb);
        let (weights_gb, kv_gb, need_gb) = model_need_scaled(&meta, m.size_bytes, ctx, crate::tuning::kv_scale_for(app, &m.name));
        // A proven bigger micro-batch takes its own compute buffer on the card.
        let need_gb = need_gb + crate::tuning::ubatch_extra_gb(app, &m.name);
        // The projector (mmproj) is paired only for image turns now, so the
        // text grade leaves it out; `vision_fit` below says whether an image
        // turn can pair it. (Counting it always graded 6 GB vision-capable
        // models "too large" on 8 GB cards that run them at full speed.)
        let proj_gb = crate::llm::find_projector_in(&projectors, &m.name)
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|md| md.len() as f64 / GIB)
            .unwrap_or(0.0);
        let params_b = if meta.effective_bpw() > 0.0 {
            (m.size_bytes as f64 * 8.0 / meta.effective_bpw()) / 1e9
        } else {
            0.0
        };
        // What this model HELD in main memory the last time its weights
        // lived there on this machine (a processor load, a split load, any
        // load on a Mac), at this context - measured by pid, not estimated.
        let ram_measured = crate::llm::load_calibration_read(app, &crate::llm::processor_record_key(&m.name))
            .filter(|c| c.matches(ctx, crate::tuning::kv_choice(app, &m.name).q8) && c.actual_gb > 0.1);
        // No card budget: the whole load is a RAM question, and the measured
        // figure answers it better than the header estimate.
        let ram_need_gb = match (free_vram_gb, &ram_measured) {
            (None, Some(c)) => c.actual_gb,
            _ => need_gb,
        };
        // A dense model that has loaded on this card at this shape is
        // graded on what the card measured, where that is less than the
        // estimate (see card_need_gb).
        let card_measured = if meta.is_moe() {
            None
        } else {
            crate::llm::load_calibration_read(app, &m.name)
                .filter(|c| c.moe_cpu_layers.is_none() && c.ctx == ctx && c.matches(ctx, crate::tuning::kv_choice(app, &m.name).q8))
                .map(|c| c.actual_gb)
        };
        let graded_need_gb = match free_vram_gb {
            Some(vram) => card_need_gb(ram_need_gb, card_measured, vram),
            None => ram_need_gb,
        };
        let mut fit = grade(graded_need_gb, free_vram_gb, free_ram_gb);
        let mut moe_offload = false;
        let mut moe_cpu_layers_pick: Option<u32> = None;
        // The tuned expert split replaces the automatics here too - the
        // badge, the router and the loader must tell one story. 0 =
        // everything on the card: the plain grade above already says
        // whether THAT fits (red on a small card, honestly).
        let tuning_now = crate::tuning::get(app, &m.name);
        let tuned_moe = tuning_now.moe_cpu_layers;
        // What the last measured load on this machine taught the split
        // budget - the loader applies it, so the grade and the Auto label
        // apply the same correction or they describe a different load.
        let correction = crate::llm::load_calibration_read(app, &m.name)
            .filter(|c| c.moe_cpu_layers.is_some())
            .map(|c| moe_budget_correction_gb(c.predicted_gb, c.actual_gb))
            .unwrap_or(0.0);
        let moe_auto_pick: Option<u32> = if meta.is_moe() {
            free_vram_gb.map(|vram| {
                if !moe_offload_wanted(need_gb, vram) {
                    0
                } else {
                    moe_cpu_layers_with(&meta, kv_gb, vram, correction)
                        .unwrap_or(meta.expert_bytes_per_layer.len()) as u32
                }
            })
        } else {
            None
        };
        if meta.is_moe() && tuned_moe == Some(0) {
            // No offload will be attempted; the full-weights grade stands.
        } else if meta.is_moe() && tuned_moe.is_some() {
            if let Some(vram) = free_vram_gb {
                let (f, pick) = tuned_split_fit(&meta, tuned_moe.unwrap(), kv_gb, vram, correction);
                fit = f;
                moe_offload = true;
                moe_cpu_layers_pick = pick;
            }
        } else if meta.is_moe() {
            if let Some(vram) = free_vram_gb {
                // The RAM side of a split: what a split load of this model
                // measured in main memory when there is a record, else the
                // whole file (the experts are most of it).
                let ram_side_gb = ram_measured
                    .as_ref()
                    .filter(|c| c.moe_cpu_layers.is_some())
                    .map(|c| c.actual_gb)
                    .unwrap_or(weights_gb);
                if moe_offload_wanted(need_gb, vram)
                    && moe_offload_fits(
                        ram_side_gb,
                        need_gb,
                        vram,
                        moe_ram_budget_gb(free_ram_gb, total_ram_gb),
                    )
                {
                    if moe_active_fraction(&meta).map_or(true, |f| f <= MOE_HIGH_ACTIVE_FRACTION) {
                        fit = Fit::Split;
                        moe_offload = true;
                        moe_cpu_layers_pick = moe_cpu_layers_with(&meta, kv_gb, vram, correction)
                            .filter(|&n| n < meta.expert_bytes_per_layer.len())
                            .map(|n| n as u32);
                    } else {
                        // The loader will still split it if the user runs
                        // it - but most of its width fires every token, so
                        // the grade tells the truth: works, slower.
                        fit = Fit::Yellow;
                    }
                }
            }
        }
        let measured_tps = stats.get(&m.name).and_then(|s| s.tps);
        let measured_tps_mlx = stats.get(&format!("mlx:{}", m.name)).and_then(|s| s.tps);
        let load_secs = stats.get(&m.name).and_then(|s| s.load_secs);
        // Evidence beats estimate: this machine has RUN this model (a
        // recorded speed stamp, on either engine - the MLX artifact of the
        // same model lives in the same memory) - "too large" would
        // contradict its own record. An estimated shortfall may claim
        // "runs slower" at worst.
        if fit == Fit::Red && (measured_tps.is_some() || measured_tps_mlx.is_some()) {
            fit = Fit::Yellow;
        }
        out.push(ModelFit {
            name: m.name,
            agent_template_ok: meta.agent_template_ok(),
            fit,
            need_gb,
            weights_gb,
            kv_gb,
            quant: meta.quant_label().to_string(),
            params_b,
            n_layers: meta.n_layers,
            context_max: meta.context_length,
            context_runtime: ctx,
            is_moe: meta.is_moe(),
            moe_auto_pick,
            tuned: !tuning_now.is_empty(),
            moe_offload,
            moe_cpu_layers: moe_cpu_layers_pick,
            measured_tps,
            measured_tps_mlx,
            load_secs,
            vision_gb: proj_gb,
            vision_fit: if proj_gb > 0.0 { Some(vision_grade(fit, need_gb, proj_gb, free_vram_gb, free_ram_gb)) } else { None },
        });
    }
    out
}

/// Command for the UI (fit badges per downloaded model).
#[tauri::command]
pub async fn assess_model_fit(app: AppHandle) -> Result<Vec<ModelFit>, String> {
    Ok(assess(&app).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_grade_has_a_rounding_margin_on_the_green_line() {
        // 0.7 * 5.2 = 3.64: a 3.65 GB need is green, a 3.8 is not.
        assert_eq!(grade(3.65, None, 5.2), Fit::Green);
        assert_eq!(grade(3.8, None, 5.2), Fit::Yellow);
    }

    #[test]
    fn vision_grade_adds_the_projector_for_dense_models_only() {
        // 6.0 GB text need on a 6.9 GB card: text green, with a 1 GB projector red.
        assert_eq!(grade(6.0, Some(6.9), 20.0), Fit::Green);
        assert_eq!(vision_grade(Fit::Green, 6.0, 1.0, Some(6.9), 20.0), Fit::Red);
        // Plenty of room: still green with the eyes.
        assert_eq!(vision_grade(Fit::Green, 3.0, 1.0, Some(6.9), 20.0), Fit::Green);
        // A split MoE keeps its grade.
        assert_eq!(vision_grade(Fit::Split, 18.0, 1.0, Some(6.9), 24.0), Fit::Split);
    }

    #[test]
    fn reclaim_returns_incumbent_footprint_to_the_right_budget() {
        // GPU budget: the card share comes back as VRAM, RAM untouched.
        assert_eq!(reclaim_adjust(Some(1.0), 16.0, 32.0, 7.0, 0.0), (Some(8.0), 16.0));
        // CPU-only: it comes back as RAM instead.
        assert_eq!(reclaim_adjust(None, 10.0, 32.0, 5.0, 0.0), (None, 15.0));
        // No incumbent: both figures untouched.
        assert_eq!(reclaim_adjust(Some(8.0), 16.0, 32.0, 0.0, 0.0), (Some(8.0), 16.0));
        // The card's own size bounds the figure: a credit on a reading
        // that never fell does not make a 4 GB card hold 7.3.
        assert_eq!(cap_at_card(Some(7.3), Some(4.0)), Some(4.0));
        assert_eq!(cap_at_card(Some(3.1), Some(4.0)), Some(3.1));
        assert_eq!(cap_at_card(Some(7.3), None), Some(7.3));
        assert_eq!(cap_at_card(None, Some(4.0)), None);
        // A split load holds both: each share goes to its own figure.
        assert_eq!(reclaim_adjust(Some(1.1), 9.0, 16.0, 2.9, 3.2), (Some(4.0), 12.2));
        // Heinrich's Mac: a credit never reads past the machine's total.
        assert_eq!(reclaim_adjust(None, 12.0, 16.0, 6.6, 0.0), (None, 16.0));
        // Total unknown (0): no cap.
        assert_eq!(reclaim_adjust(None, 12.0, 0.0, 6.6, 0.0), (None, 18.6));
        // A Mac with a measured record: the estimate and the measured figure
        // describe the same weights - credit the larger once, not both.
        assert_eq!(reclaim_adjust(None, 4.1, 8.0, 3.7, 0.8), (None, 7.8));
        assert_eq!(reclaim_adjust(None, 4.1, 8.0, 0.8, 3.7), (None, 7.8));
    }

    /// The 0.4.0-beta.1 field case (4060 Ti, balanced lean): with a ~7 GB
    /// model loaded, raw free VRAM collapses to ~1 GB, EVERY candidate
    /// grades yellow, and tier-first ordering stops discriminating - so raw
    /// capability picks the 30B. With the incumbent's footprint reclaimed,
    /// the incumbent-class model grades green again and out-ranks the
    /// yellow 30B under balanced ordering.
    #[test]
    fn reclaim_keeps_tiers_discriminating_while_a_model_is_loaded() {
        let (free_raw, ram) = (Some(1.0), 18.0);
        // Without reclaim: both the 7 GB incumbent-class model and the
        // 13 GB big model grade red on a GPU machine - the tier can't tell
        // them apart.
        assert_eq!(grade(7.0, free_raw, ram), Fit::Red);
        assert_eq!(grade(13.0, free_raw, ram), Fit::Red);
        // With the incumbent's 7 GB reclaimed (card is really 8 GB):
        let (free, ram) = reclaim_adjust(free_raw, ram, 32.0, 7.0, 0.0);
        assert_eq!(grade(7.0, free, ram), Fit::Green);
        assert_eq!(grade(13.0, free, ram), Fit::Red);
    }

    /// The 2026-08-22 bench box: 8 GB card, 32 GB RAM (~26 free), the
    /// 21 GB Qwen3.6-35B-A3B. Bigger than the card -> offload wanted; the
    /// file fits RAM -> offload fits. The same file on a 16 GB box does not.
    #[test]
    fn moe_offload_rules() {
        assert!(moe_offload_wanted(22.8, 7.8));
        assert!(!moe_offload_wanted(4.0, 7.8));
        assert!(moe_offload_fits(21.0, 22.8, 7.8, 26.0));
        assert!(!moe_offload_fits(21.0, 22.8, 7.8, 12.0));
        // gpt-oss-20b (12 GB) on the same box.
        assert!(moe_offload_fits(12.0, 13.8, 7.8, 26.0));
        // The RAM budget is total-minus-reserve when free is lower: the
        // 31.8 GB box with 18 GB in use (13.8 free) still budgets 24.8 GB,
        // so the 21 GB file fits; a 16 GB box (reserve 6.4) budgets 9.6.
        assert!((moe_ram_budget_gb(13.8, 31.8) - 24.8).abs() < 0.01);
        assert!(moe_offload_fits(21.0, 22.8, 6.9, moe_ram_budget_gb(13.8, 31.8)));
        assert!(!moe_offload_fits(21.0, 22.8, 7.8, moe_ram_budget_gb(9.0, 15.8)));
    }

    #[test]
    fn grades_make_sense() {
        // 6 GB fits in 8 GB free (≤ 0.9×8); a dense 7.5 GB does not - and a
        // dense model loads fully on the card or not at all: red, not yellow.
        assert_eq!(grade(6.0, Some(8.0), 16.0), Fit::Green);
        assert_eq!(grade(7.5, Some(8.0), 16.0), Fit::Red);
        assert_eq!(grade(6.0, Some(12.0), 16.0), Fit::Green);
        assert_eq!(grade(40.0, Some(8.0), 16.0), Fit::Red);
        // Tiers: split is a top-tier grade, yellow below, red bottom.
        assert_eq!(Fit::Split.tier(), Fit::Green.tier());
        assert!(Fit::Yellow.tier() < Fit::Split.tier());
        assert!(Fit::Split.is_fast() && !Fit::Yellow.is_fast());
        // CPU-only
        assert_eq!(grade(4.0, None, 16.0), Fit::Green);
        assert_eq!(grade(13.0, None, 16.0), Fit::Yellow);
        assert_eq!(grade(20.0, None, 16.0), Fit::Red);
    }

    #[test]
    fn a_dense_model_that_loaded_on_the_card_is_graded_on_what_it_measured() {
        // Estimated just over the line of a 4 GB card, measured under it.
        assert_eq!(grade(3.67, Some(4.0), 16.0), Fit::Red);
        assert_eq!(grade(card_need_gb(3.67, Some(3.22), 4.0), Some(4.0), 16.0), Fit::Green);
        // No record: the estimate stands.
        assert_eq!(card_need_gb(3.67, None, 4.0), 3.67);
        // A higher measurement does not replace the estimate.
        assert_eq!(card_need_gb(3.3, Some(3.5), 4.0), 3.3);
        // An estimate larger than the card: a measurement cannot exceed
        // what the card holds, so it proves nothing.
        assert_eq!(card_need_gb(9.0, Some(7.0), 8.0), 9.0);
        assert_eq!(grade(card_need_gb(9.0, Some(7.0), 8.0), Some(8.0), 16.0), Fit::Red);
        // An implausible record is ignored.
        assert_eq!(card_need_gb(3.67, Some(0.0), 4.0), 3.67);
    }

    /// Synthetic header approximating a Muse-Glimmer-class 30B MoE 2-bit
    /// (48 layers, GQA 8 kv-heads, head_dim 128) and a gemma-class 4B Q4.
    fn meta(n_layers: u64, n_kv_heads: u64, head_dim: u64, trained_ctx: u64) -> GgufMeta {
        GgufMeta {
            architecture: "test".into(),
            template_tools: true,
            template_strict_alternation: false,
            size_label: String::new(),
            n_layers,
            n_heads: n_kv_heads * 4,
            n_kv_heads,
            embedding_length: n_kv_heads * 4 * head_dim,
            context_length: trained_ctx,
            key_length: head_dim,
            file_type: 0,
            n_experts: 0,
            n_experts_used: 0,
            ff_expert_len: 0,
            ff_shared_expert_len: 0,
            n_attn_layers: 0,
            expert_bytes_per_layer: Vec::new(),
            non_expert_bytes: 0,
            split_no: 0,
            split_count: 1,
            total_bytes: 0,
            ..GgufMeta::default()
        }
    }

    /// A synthetic MoE meta shaped like a real file's tensor split.
    #[test]
    fn active_fraction_separates_cold_experts_from_surgery_moes() {
        // Whittle-27B: 16-of-64 slivers of width 192 + a 5120-wide shared
        // expert = 8192 of 17408 every token. A split would crawl.
        let mut m = meta(64, 2, 256, 262144);
        m.n_experts = 64;
        m.n_experts_used = 16;
        m.ff_expert_len = 192;
        m.ff_shared_expert_len = 5120;
        let f = moe_active_fraction(&m).unwrap();
        assert!((f - 8192.0 / 17408.0).abs() < 1e-9);
        assert!(f > MOE_HIGH_ACTIVE_FRACTION);
        // Nemotron 3.5: 6-of-128 of width 1856 + shared 3712 = cold experts.
        m.n_experts = 128;
        m.n_experts_used = 6;
        m.ff_expert_len = 1856;
        m.ff_shared_expert_len = 3712;
        assert!(moe_active_fraction(&m).unwrap() < MOE_HIGH_ACTIVE_FRACTION);
        // No width metadata: fall back to the plain count ratio (8-of-128).
        m.ff_expert_len = 0;
        m.ff_shared_expert_len = 0;
        m.n_experts_used = 8;
        assert!((moe_active_fraction(&m).unwrap() - 0.0625).abs() < 1e-9);
        // Dense: no verdict.
        m.n_experts = 0;
        assert!(moe_active_fraction(&m).is_none());
    }

    fn moe_meta(n_layers: usize, expert_layer_gib: f64, non_expert_gib: f64) -> GgufMeta {
        let mut m = meta(n_layers as u64, 2, 256, 262144);
        m.n_experts = 256;
        m.n_experts_used = 8;
        m.expert_bytes_per_layer = vec![(expert_layer_gib * GIB) as u64; n_layers];
        m.non_expert_bytes = (non_expert_gib * GIB) as u64;
        m
    }

    /// A 35B model with an 11 GB per-layer token table (the real tensor
    /// tables of a three-shard Q4_K_M: 40 layers of 0.42 GiB experts, 13.75
    /// GiB of everything else, 10.73 of it the table). The engine reads the
    /// table from the file on demand, so it is on neither the card's bill
    /// nor main memory's. Measured on a 4060 Ti 8 GB with 32 GB: 4.4 GB on
    /// the card with every expert in main memory, 19.6 GB held in memory.
    #[test]
    fn a_table_read_on_demand_costs_neither_the_card_nor_memory() {
        let mut m = moe_meta(40, 0.421875, 13.75);
        let size = (30.64 * GIB) as u64;
        // Counted as held, as it was: the model reads as too big for the
        // card even with every expert in main memory, and for 32 GB.
        // The real file's cache at 32,768 tokens (its attention is on a
        // part of its layers; the helper's made-up heads are not its).
        let kv = 0.62;
        let (weights, _, _) = model_need(&m, size, 32768);
        let need = weights + kv + 0.8;
        assert!(moe_need_gb(&m, 40, kv) > 14.0);
        assert_eq!(moe_cpu_layers(&m, kv, 6.9), Some(40));
        assert!(!moe_offload_fits(weights, need, 6.9, moe_ram_budget_gb(25.0, 32.0)));
        // Read on demand.
        m.lazy_table_bytes = (10.73 * GIB) as u64;
        m.embd_bytes = (11.23 * GIB) as u64;
        let (weights, _, _) = model_need(&m, size, 32768);
        let need = weights + kv + 0.8;
        assert!((weights - 19.91).abs() < 0.01, "{weights}");
        let all_in_memory = moe_need_gb(&m, 40, kv);
        assert!(all_in_memory > 3.5 && all_in_memory < 5.0, "{all_in_memory}");
        // A split that leaves the headroom: a few layers' experts on the card.
        let n = moe_cpu_layers(&m, kv, 6.9).unwrap();
        assert!((34..40).contains(&n), "{n}");
        assert!(moe_need_gb(&m, n, kv) <= 6.9 - MOE_VRAM_HEADROOM_GB);
        assert!(moe_offload_fits(weights, need, 6.9, moe_ram_budget_gb(25.0, 32.0)));
        // 16 GB of main memory still does not carry it.
        assert!(!moe_offload_fits(weights, need, 6.9, moe_ram_budget_gb(10.0, 16.0)));
    }

    /// The N-picker against the 2026-08-23 audit numbers (real tensor tables
    /// of the three bench models, 7.8 GiB free on the 4060 Ti): it must land
    /// on or just above the measured best N (34 vs 32, 14 vs 12, 27 vs 24) -
    /// never below, which is the oversubscription side.
    #[test]
    fn moe_cpu_layers_matches_the_audit() {
        // Qwen3.6-35B-A3B: 40 layers x ~0.48 GiB experts, 2.38 GiB other, KV@8k 0.62
        let qwen = moe_meta(40, 18.22 / 40.0, 2.38);
        assert_eq!(moe_cpu_layers(&qwen, 0.62, 7.8), Some(34));
        assert_eq!(moe_cpu_layers(&qwen, 0.62, 15.5), Some(17));
        assert_eq!(moe_cpu_layers(&qwen, 0.62, 23.5), Some(0));
        // gpt-oss-20b: 24 x 0.395, 1.33 other, KV 0.38
        let oss = moe_meta(24, 9.48 / 24.0, 1.33);
        assert_eq!(moe_cpu_layers(&oss, 0.38, 7.8), Some(14));
        assert_eq!(moe_cpu_layers(&oss, 0.38, 15.5), Some(0));
        // Gemma-4 26B-A4B: 30 x 0.399, 1.47 other, KV 3.28 (mean kv-heads)
        let gemma = moe_meta(30, 11.96 / 30.0, 1.47);
        assert_eq!(moe_cpu_layers(&gemma, 3.28, 7.8), Some(27));
        // A learned correction moves the pick: +1.5 GB (the estimate
        // over-counted) puts ~3 more layers on the card; -1 GB takes 2 off.
        assert_eq!(moe_cpu_layers_with(&qwen, 0.62, 7.8, 1.5), Some(31));
        assert_eq!(moe_cpu_layers_with(&qwen, 0.62, 7.8, -1.0), Some(36));
        assert!((moe_budget_correction_gb(6.6, 5.9) - 0.7).abs() < 1e-9);
        assert_eq!(moe_budget_correction_gb(6.6, 9.0), -1.0);
        assert_eq!(moe_budget_correction_gb(6.6, 3.0), 1.5);
        assert_eq!(moe_budget_correction_gb(6.6, 0.0), 0.0);
        // Unknown split -> None (caller pins everything).
        let dense_like = meta(40, 2, 256, 262144);
        assert_eq!(moe_cpu_layers(&dense_like, 0.62, 7.8), None);
        // Even all-on-CPU too big for the card -> Some(n_layers), still pin all.
        let tiny_card = moe_cpu_layers(&gemma, 3.28, 4.0);
        assert_eq!(tiny_card, Some(30));
    }

    #[test]
    fn kv_estimate_reads_windows_and_per_layer_heads() {
        // gemma4-shaped: 35 layers, 28 sliding at 512 tokens, K/V 512
        // full / 256 windowed, 1 KV head. At 32k the old math charged all
        // 35 layers at full context (~2.2 GB); the honest figure is the 7
        // global layers plus a whisper for the windowed ones.
        let mut g = meta(35, 1, 512, 131072);
        g.value_length = 512;
        g.sliding_window = 512;
        g.swa_pattern_read = true;
        g.swa_layers = 28;
        g.key_length_swa = 256;
        g.value_length_swa = 256;
        let (_, kv, _) = model_need(&g, 3 * 1024 * 1024 * 1024, 32768);
        assert!(kv < 0.55, "windowed layers must not pay full context: {kv}");
        assert!(kv > 0.40, "the 7 global layers still count: {kv}");
        // Same header without the window: all 35 at full context.
        let mut g2 = meta(35, 1, 512, 131072);
        g2.value_length = 512;
        let (_, kv_full, _) = model_need(&g2, 3 * 1024 * 1024 * 1024, 32768);
        assert!(kv_full > 2.0, "full attention keeps the old cost: {kv_full}");

        // lfm2-shaped hybrid: 24 layers, only 6 attention, per-layer head
        // sum 48 (mean 2 diluted by zeros). The sum wins: 8 heads on the
        // 6 real layers, not 2 on 24.
        let mut l = meta(24, 2, 64, 128000);
        l.n_attn_layers = 6;
        l.kv_heads_sum = 48;
        let (_, kv_l, _) = model_need(&l, 4 * 1024 * 1024 * 1024, 8192);
        let expected = 8.0 * 6.0 * (64.0 + 64.0) * 8192.0 * 2.0 / (1024.0 * 1024.0 * 1024.0);
        assert!((kv_l - expected).abs() < 0.01, "sum-based KV: {kv_l} vs {expected}");
    }

    #[test]
    fn the_room_beside_is_what_is_free_now_in_the_pool_models_load_into() {
        // A card: its free memory and the card's margin.
        let card = MachineFigures { total_ram_gb: 32.0, avail_ram_gb: 22.0, free_vram_gb: Some(2.1) };
        assert_eq!(room_beside_now(&card, 0.75, 1.0), (2.1, 0.75));
        // No card (or an Apple Silicon Mac): the computer's own memory.
        let shared = MachineFigures { total_ram_gb: 16.0, avail_ram_gb: 6.3, free_vram_gb: None };
        assert_eq!(room_beside_now(&shared, 0.75, 1.0), (6.3, 1.0));
    }

    #[test]
    fn a_model_beside_another_takes_the_room_its_turn_needs() {
        const GB: u64 = 1024 * 1024 * 1024;
        // A 3B model as measured: 26 layers, 8 heads of 128, 2.0 GB of
        // weights. Alone at 32,768 it needs about 6 GB; at 8,192 about 3.6.
        let small = meta(26, 8, 128, 262144);
        let alone = model_need(&small, 2 * GB, 32768).2;
        let beside = model_need(&small, 2 * GB, 8192).2;
        assert!(alone > 5.5 && alone < 6.5, "{alone}");
        assert!(beside > 3.3 && beside < 3.9, "{beside}");

        // An 8 GB card with a 2.6 GB model on it: 5.0 GB free. A memory
        // answer of about 2,300 tokens and its reply: the floor holds it,
        // and the model fits beside with the margin kept.
        assert_eq!(second_seat_ctx(&small, 2 * GB, 3_300, 32768, 5.0, 0.75), Some(8192));
        // A longer turn takes the next rung when that still fits...
        assert_eq!(second_seat_ctx(&small, 2 * GB, 12_000, 32768, 5.5, 0.75), Some(16384));
        // ...and when it does not fit, the models are swapped, as before.
        assert_eq!(second_seat_ctx(&small, 2 * GB, 12_000, 32768, 5.0, 0.75), None);
        // The margin is part of the sum: just the model is not enough room.
        assert_eq!(second_seat_ctx(&small, 2 * GB, 3_300, 32768, beside + 0.5, 0.75), None);
        assert_eq!(second_seat_ctx(&small, 2 * GB, 3_300, 32768, beside + 0.8, 0.75), Some(8192));
        // A turn longer than the model takes alone cannot be held beside.
        assert_eq!(second_seat_ctx(&small, 2 * GB, 40_000, 32768, 64.0, 0.75), None);
        // Never more than the model takes alone, or than it was trained for.
        assert_eq!(second_seat_ctx(&small, 2 * GB, 3_300, 4096, 64.0, 0.75), Some(4096));
        let short = meta(26, 8, 128, 4096);
        assert_eq!(second_seat_ctx(&short, 2 * GB, 3_300, 32768, 64.0, 0.75), Some(4096));
        // A low-spec machine: nothing free beside the model in hand.
        assert_eq!(second_seat_ctx(&small, 2 * GB, 3_300, 32768, 1.0, 0.75), None);
    }

    #[test]
    fn choose_ctx_covers_the_configs_that_matter() {
        const GB: u64 = 1024 * 1024 * 1024;
        let muse = meta(48, 8, 128, 131072); // ~12GB file below
        let small = meta(30, 8, 256, 32768); // ~4.6GB file below

        // The flagship: 32GB machine (reports 31.8) + 8GB card (7.8 free).
        // A DENSE 12GB model cannot load on an 8GB card at any context
        // (fit-truth 09-01: the engine puts weights + cache in graphics
        // memory); the card-aware floor bottoms out at 4096 and the grade
        // is red regardless. (Real Muse is MoE and keeps its 16k via the
        // expert split - the MoE case below.)
        assert_eq!(choose_ctx(&muse, 12 * GB, 31.8, Some(7.8)), 4096);

        // Same machine, CPU-only (safe mode): RAM tier holds - 16384 for a
        // big model on a 30GB+ box.
        assert_eq!(choose_ctx(&muse, 12 * GB, 31.8, None), 16384);

        // Muse on a 24GB card: fully-on-GPU at 32k (weights 12 + kv ~6.4
        // + overhead < 21.6) - take the green rung.
        assert_eq!(choose_ctx(&muse, 12 * GB, 31.8, Some(24.0)), 32768);

        // Muse on a 16GB-RAM / 4GB-VRAM box: dense past the card - the
        // card-aware floor steps to the bottom rung (red either way).
        assert_eq!(choose_ctx(&muse, 12 * GB, 15.8, Some(4.0)), 4096);

        // Small model on an 8GB-RAM box (reports 7.8): tier says 8k, but a
        // 12GB card carries 16k+ KV fully on GPU - upgraded, RAM untouched.
        assert!(choose_ctx(&small, 46 * GB / 10, 7.8, Some(12.0)) >= 16384);

        // Small model, 12GB machine (reports 11.7), no GPU: the 32k small-
        // model tier (the agent runway) survives the usable-RAM reporting.
        assert_eq!(choose_ctx(&small, 46 * GB / 10, 11.7, None), 32768);

        // Never past the trained context: an 8k-trained model stays 8k on
        // any hardware.
        let short = meta(30, 8, 256, 8192);
        assert_eq!(choose_ctx(&short, 46 * GB / 10, 31.8, Some(24.0)), 8192);
    }

    #[test]
    fn model_need_on_real_models() {
        let dir = std::path::Path::new("/home/solar/.local/share/com.solar.yourowai/models");
        for name in ["gemma-4-E2B-it-Q4_K_M.gguf", "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf"] {
            let p = dir.join(name);
            if !p.exists() {
                continue;
            }
            let meta = crate::gguf::read_meta(&p).unwrap();
            let size = std::fs::metadata(&p).unwrap().len();
            let (w, kv, need) = model_need(&meta, size, 8192);
            let on_card_w = (size.saturating_sub(meta.embd_bytes)) as f64 / GIB;
            eprintln!("{name}: weights={w:.2}GB on card={on_card_w:.2}GB kv@8k={kv:.2}GB need={need:.2}GB");
            // The need is the ON-CARD weights plus cache and overhead; the
            // embedding tables (1.8 GB of Gemma E2B) never ride the card.
            assert!(w > 0.1 && need > on_card_w);
        }
    }
}

#[cfg(test)]
mod catalog_grade_tests {
    use super::*;

    fn v(size: f64, min_ram: f64, moe: bool) -> CatalogVariantIn {
        CatalogVariantIn { key: "x".into(), size_gb: size, min_ram_gb: min_ram, is_moe: moe }
    }

    #[test]
    fn dense_on_a_card_is_gpu_or_too_big_never_cpu() {
        let f = MachineFigures { total_ram_gb: 32.0, avail_ram_gb: 20.0, free_vram_gb: Some(7.0) };
        assert_eq!(grade_catalog_variant(&v(4.0, 8.0, false), &f, false, "card").mode, "gpu");
        assert_eq!(grade_catalog_variant(&v(6.0, 8.0, false), &f, false, "card").mode, "too-big");
        // Room for a project: the same card holds a 4 GB file with the
        // larger window, a file at the edge of the card does not, and a
        // model that does not run on the card never does.
        assert!(grade_catalog_variant(&v(4.0, 8.0, false), &f, false, "card").project);
        assert!(!grade_catalog_variant(&v(6.0, 8.0, false), &f, false, "card").project);
    }

    #[test]
    fn moe_bigger_than_the_card_splits_when_ram_carries_it() {
        let f = MachineFigures { total_ram_gb: 32.0, avail_ram_gb: 20.0, free_vram_gb: Some(7.0) };
        assert_eq!(grade_catalog_variant(&v(21.0, 16.0, true), &f, false, "card").mode, "moe-split");
        let small = MachineFigures { total_ram_gb: 16.0, avail_ram_gb: 8.0, free_vram_gb: Some(7.0) };
        assert_eq!(grade_catalog_variant(&v(21.0, 16.0, true), &small, false, "card").mode, "too-big");
    }

    #[test]
    fn a_large_moe_in_parts_is_offered_only_where_it_is_comfortable() {
        // Qwen4-35B-A3B: 32.9 GB in three parts, floor 48 GB. Measured on a
        // 32 GB machine with an 8 GB card (2026-12-09): it runs, and free
        // memory falls to about half a gigabyte. Not offered there.
        let qwen4 = v(32.9, 48.0, true);
        let at_32 = MachineFigures { total_ram_gb: 32.0, avail_ram_gb: 20.0, free_vram_gb: Some(7.5) };
        assert_eq!(grade_catalog_variant(&qwen4, &at_32, false, "card").mode, "too-big");
        let at_48 = MachineFigures { total_ram_gb: 48.0, avail_ram_gb: 36.0, free_vram_gb: Some(7.5) };
        assert_eq!(grade_catalog_variant(&qwen4, &at_48, false, "card").mode, "moe-split");
        // Without a card (a 36 GB Mac, say) the floor decides.
        let mac_36 = MachineFigures { total_ram_gb: 36.0, avail_ram_gb: 28.0, free_vram_gb: None };
        assert_eq!(grade_catalog_variant(&qwen4, &mac_36, true, "card").mode, "too-big");
    }

    #[test]
    fn no_card_grades_against_available_ram_and_names_unified_gpu() {
        // The 8 GB Air: 2.3 GB models graded "Too large" from strict free
        // pages; against vm_stat's available figure they are green - and
        // the matrix loaded them at 29 tok/s.
        let air = MachineFigures { total_ram_gb: 8.0, avail_ram_gb: 5.5, free_vram_gb: None };
        let g = grade_catalog_variant(&v(2.3, 8.0, false), &air, true, "card");
        assert_eq!((g.mode.as_str(), g.fit), ("gpu", Fit::Green));
        let cpu_box = MachineFigures { total_ram_gb: 8.0, avail_ram_gb: 5.5, free_vram_gb: None };
        assert_eq!(grade_catalog_variant(&v(2.3, 8.0, false), &cpu_box, false, "card").mode, "cpu");
        assert_eq!(grade_catalog_variant(&v(4.0, 8.0, false), &cpu_box, false, "card").fit, Fit::Yellow);
        assert_eq!(grade_catalog_variant(&v(9.0, 8.0, false), &cpu_box, false, "card").mode, "too-big");
        assert_eq!(grade_catalog_variant(&v(2.3, 16.0, false), &cpu_box, false, "card").mode, "too-big");
    }

    #[test]
    fn catalog_estimate_and_header_estimate_share_thresholds() {
        // Same grade() call underneath: a stand-in need that the card holds
        // at 90% is green exactly like a header-measured one.
        let f = MachineFigures { total_ram_gb: 32.0, avail_ram_gb: 20.0, free_vram_gb: Some(7.0) };
        let need = estimate_need_gb(5.0);
        assert_eq!(grade(need, f.free_vram_gb, f.avail_ram_gb), grade_catalog_variant(&v(5.0, 8.0, false), &f, false, "card").fit);
    }
}

#[cfg(test)]
mod tuned_split_tests {
    use super::*;

    #[test]
    fn unreadable_table_is_runs_slower_with_pick_unknown_not_one_layer() {
        let meta = GgufMeta { n_layers: 24, n_experts: 32, n_experts_used: 4, ..Default::default() };
        assert_eq!(tuned_split_fit(&meta, 5, 0.3, 7.0, 0.0), (Fit::Yellow, None));
    }

    #[test]
    fn tuned_split_uses_the_picker_headroom_and_correction() {
        let meta = GgufMeta {
            n_layers: 24,
            n_experts: 32,
            n_experts_used: 4,
            expert_bytes_per_layer: vec![150_000_000; 24],
            non_expert_bytes: 1_000_000_000,
            ..Default::default()
        };
        // All experts on the CPU: ~0.93 GB non-expert + 0.3 kv + 0.8 = 2.03 on the card.
        let (fit, pick) = tuned_split_fit(&meta, 24, 0.3, 3.5, 0.0);
        assert_eq!((fit, pick), (Fit::Split, Some(24)));
        // Zero on the CPU on a small card: over the headroom - runs slower, pick kept.
        let (fit, pick) = tuned_split_fit(&meta, 0, 0.3, 3.5, 0.0);
        assert_eq!((fit, pick), (Fit::Yellow, Some(0)));
        // A learned correction widens the budget exactly like the loader's picker.
        let (fit, _) = tuned_split_fit(&meta, 0, 0.3, 3.5, 3.0);
        assert_eq!(fit, Fit::Split);
        // A pin past the layer count clamps to the table, never below it.
        assert_eq!(tuned_split_fit(&meta, 99, 0.3, 7.0, 0.0).1, Some(24));
    }
}
