import { modelFamilies } from "../data/recommended-models";

/**
 * Utility functions for formatting model names for display
 */

/**
 * Convert a model filename to a user-friendly display name
 * 
 * Examples:
 * - "phi-3-mini-q4.gguf" → "Phi-3 Mini"
 * - "llama-3.2-3b-instruct-q4_k_m.gguf" → "Llama 3.2 3B Instruct"
 * - "mistral-7b-instruct-v0.2-Q4_0.gguf" → "Mistral 7B Instruct v0.2"
 */
// filename -> the catalog's own display name ("Qwen 3.6 35B-A3B (MoE)") -
// always nicer than anything derived from the file name.
let catalogNames: Map<string, string> | null = null;
function catalogName(filename: string): string | undefined {
  if (!catalogNames) {
    catalogNames = new Map();
    for (const fam of modelFamilies) {
      for (const v of fam.variants ?? []) {
        if (v.filename) catalogNames.set(v.filename, fam.name);
      }
    }
  }
  return catalogNames.get(filename);
}

export function formatModelDisplayName(filename: string): string {
  const fromCatalog = catalogName(filename);
  if (fromCatalog) return fromCatalog;
  // Remove file extension
  let name = filename.replace(/\.gguf$/i, '');
  // Shard suffix and dynamic-quant markers carry no meaning for a reader.
  name = name.replace(/-\d{5}-of-\d{5}$/, '');
  name = name.replace(/-?UD-(IQ|Q)[\w]+$/i, '');
  name = name.replace(/-?IQ\d[\w]*$/i, '');
  
  // Remove common quantization patterns at the end
  name = name.replace(/-?(q4|q5|q6|q8|Q4_0|Q4_K_M|Q5_0|Q5_K_M|Q6_K|Q8_0|f16|f32)$/i, '');
  name = name.replace(/-?(q4_k_m|q5_k_m|q4_k_s|q5_k_s|q6_k|q8_0)$/i, '');
  
  // Remove trailing dashes/underscores
  name = name.replace(/[-_]+$/, '');
  
  // Replace dashes and underscores with spaces
  name = name.replace(/[-_]+/g, ' ');
  
  // Capitalize each word, but preserve version numbers and special patterns
  name = name.split(' ').map(word => {
    // Don't capitalize if it's a version number pattern (e.g., "v0.2", "3.2")
    if (/^v?\d+(\.\d+)*$/.test(word)) {
      return word;
    }
    
    // Keep size indicators uppercase (e.g., "3B", "7B", "13B")
    if (/^\d+[bB]$/.test(word)) {
      return word.toUpperCase();
    }
    
    // Capitalize first letter of regular words
    return word.charAt(0).toUpperCase() + word.slice(1).toLowerCase();
  }).join(' ');
  
  return name;
}


/**
 * Display name that includes the size variant, so two models from the same
 * family (e.g. Gemma 4 E2B vs E4B) are distinguishable in pickers. Matches
 * the downloaded file against the catalog; falls back to filename formatting.
 */
export function richModelName(filename: string): string {
  for (const family of modelFamilies) {
    const variant = family.variants.find((v) => v.filename === filename);
    if (!variant) continue;
    const title = `${family.name} ${variant.parameterCount}`;
    // Two files of one model size (a smaller and a larger build of the same
    // model) would read the same: the file's size tells them apart, in the
    // unit the Offline Models page shows.
    const twins = family.variants.filter((v) => v.parameterCount === variant.parameterCount);
    if (twins.length > 1 && variant.size > 0) {
      return `${title} · ${((variant.size * 1e9) / 2 ** 30).toFixed(1)} GB`;
    }
    return title;
  }
  return formatModelDisplayName(filename);
}

/**
 * Short label for an AI card: names the Auto mode, or the pinned model
 * with prefixes and quantization noise stripped.
 */
export function formatModelForCard(model: string | undefined | null): string {
  if (!model || model === 'auto:offline') return 'Auto - Offline Only';
  if (model === 'auto:my-hardware') return 'Auto - Offline Only';
  if (model === 'auto:online-offline') return 'Auto - Online and Offline';
  if (model.startsWith('online:')) return formatModelDisplayName(model.slice(7));
  if (model.startsWith('external:')) return formatModelDisplayName(model.slice(9));
  return richModelName(model);
}
