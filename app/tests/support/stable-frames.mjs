// The five frames of one view must be identical before they count as its
// capture. A view that changed while its frames were taken (a reload that
// started after the readiness check, a dialog still closing) is taken again
// from readiness, up to FRAME_ATTEMPTS times. If no set agrees, the last set
// is kept and marked unstable, so the comparison reports its repeat noise.
// Found in the 2026-11-28 night run: the shared vault views at en/800 and
// several 0.4 views were captured mid-change.
export const FRAME_ATTEMPTS = 4;

export async function takeStable(takeOnce, attempts = FRAME_ATTEMPTS) {
  let result;
  for (let attempt = 1; attempt <= attempts; attempt++) {
    result = await takeOnce(attempt);
    if (new Set(result.frames.map(frame => frame.file)).size === 1) return {...result, attempts: attempt, stable: true};
  }
  return {...result, attempts, stable: false};
}
