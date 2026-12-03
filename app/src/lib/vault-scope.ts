// Lists the vault screen reads from the connected vault, kept with the vault
// they were read from.
export type ForVault<T> = {vault: string; items: readonly T[]};

/** The items to show while `vault` is connected: none when they were read
 * from another vault. After a switch the previous vault's bundle cards would
 * otherwise stay, and editing one could save its definition into the new
 * vault, until the new vault's list arrives (or for good if that read fails). */
const none: readonly never[] = [];
export function forVault<T>(held: ForVault<T> | undefined, vault: string | undefined): readonly T[] {
  return held && vault !== undefined && held.vault === vault ? held.items : none;
}

// One value the vault screen reads from the connected vault (such as the
// overlap groups), kept with the vault it was read from.
export type HeldFor<T> = {vault: string; value: T};

/** The value to show while `vault` is connected: none when it was read from
 * another vault. After a switch the previous vault's overlap pairs would
 * otherwise stay, and "Alternatives" on one would open the bundle editor for
 * the new vault with the previous vault's skill ids. */
export function heldFor<T>(held: HeldFor<T> | undefined, vault: string | undefined): T | undefined {
  return held && vault !== undefined && held.vault === vault ? held.value : undefined;
}
