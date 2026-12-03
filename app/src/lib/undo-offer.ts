// The vault screen offers Undo when it opens after a change saved elsewhere
// (settings, a project import). The window keeps that offer between visits.
export type UndoOfferEvent = "saved" | "unchanged" | "vault-chosen" | "undone" | "undo-failed";

/** The offer after `event`. The undo command reverts the latest change of
 * the vault connected at that moment, so the offer ends when another vault is
 * chosen (it was for the previous vault) and when the undo has run (offering
 * it again would revert the revert). A failed undo reverted nothing. */
export function undoOfferAfter(offer: boolean, event: UndoOfferEvent): boolean {
  switch (event) {
    case "saved": return true;
    case "unchanged": case "vault-chosen": case "undone": return false;
    case "undo-failed": return offer;
  }
}
