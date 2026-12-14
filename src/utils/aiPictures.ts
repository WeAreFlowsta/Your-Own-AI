// The address an AI's picture is shown from. A message on screen holds the
// address its AI's picture had when the message was shown, so an address
// that was handed out is never taken away while the app runs: the same
// picture keeps the address it has, and a changed picture gets a new one
// while the old one goes on showing where it already is. (Pictures are
// small and change rarely; the few held for a run cost little.)

const held = new Map<string, { mark: string; url: string }>();

/** A short mark of a picture's bytes: its length and a running hash. */
function markOf(bytes: Uint8Array): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193);
  }
  return `${bytes.length}:${h >>> 0}`;
}

/** The address to show this AI's picture from. */
export function pictureAddress(aiId: string, data: ArrayLike<number>): string {
  const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
  const mark = markOf(bytes);
  const was = held.get(aiId);
  if (was && was.mark === mark) return was.url;
  const url = URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" }));
  held.set(aiId, { mark, url });
  return url;
}
