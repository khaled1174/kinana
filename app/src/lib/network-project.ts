// 0.8 phase 1 (KIN-28, owner decision 2026-12-04): a project on a network
// volume. The engine refuses every write there until the user consents for
// the project (NETWORK_PROJECT_CONSENT_REQUIRED); the app asks once, before
// the first preview, and the consent can be withdrawn from the project page.
export type NetworkProject={project:string;network:boolean;volume:string|null;consented:boolean;changed:boolean;dry_run:boolean};

/** The mode a new activation starts with: copy on a network project (a link
 * there points to the vault on this Mac), link elsewhere. */
export function defaultMode(network:NetworkProject|null):"link"|"copy" {
 return network?.network?"copy":"link";
}

/** Whether the consent panel comes before the preview: a network project
 * without consent, or the engine refused for want of it. */
export function needsConsent(network:NetworkProject|null,error?:{code:string}|null):boolean {
 return error?.code==="NETWORK_PROJECT_CONSENT_REQUIRED"||(!!network?.network&&!network.consented);
}

/** Whether a link carries the warning: it is broken from any other machine
 * and from the server itself. */
export function linkWarning(network:NetworkProject|null,mode:string):boolean {
 return !!network?.network&&mode==="link";
}
