import { invoke } from "@tauri-apps/api/core";

/**
 * The model that is answering right now, or null: the one that wrote the
 * latest reply while it is still loaded, otherwise the model in hand.
 *
 * The header's model chip must come from here, never from
 * localStorage("currentModel") - that is only the remembered pick, and
 * painting it green put a loaded-looking chip over a server with no model
 * (field 09-03). Two models can be ready at once; the chip names the one
 * that answers, and every page asks here so they agree.
 */
export async function loadedModelNow(): Promise<string | null> {
  try {
    const m = await invoke<string | null>("get_answering_model");
    if (!m) return null;
    return (await invoke<boolean>("is_model_ready", { model: m })) ? m : null;
  } catch {
    return null;
  }
}

/** Is this model loaded and able to answer now, whichever seat holds it? */
export async function modelIsReady(model: string): Promise<boolean> {
  try {
    return await invoke<boolean>("is_model_ready", { model });
  } catch {
    return false;
  }
}

/** The other model kept ready beside the one named, when there is one. */
export async function alsoReadyBeside(model: string | null): Promise<string | null> {
  try {
    const all = await invoke<{ model: string }[]>("get_loaded_models");
    return all.map((m) => m.model).find((m) => m !== model) ?? null;
  } catch {
    return null;
  }
}
