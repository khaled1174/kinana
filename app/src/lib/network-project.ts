// 0.8 phase 1 (KIN-28, owner decision 2026-12-04): a project on a network
// volume. The engine refuses every write there until the user consents for
// the project (NETWORK_PROJECT_CONSENT_REQUIRED); the app asks once, before
// the first preview, and the consent can be withdrawn from the project page.
export type NetworkProject={project:string;network:boolean;volume:string|null;consented:boolean;changed:boolean;dry_run:boolean;vault_copy_only?:boolean};

/** Default to a portable copy until both the project and vault are known.
 * A network vault always needs a copy, even after an explicit link choice. */
export function activationMode(network:NetworkProject|null,selected:string|null=null):string {
 if(network?.vault_copy_only)return "copy";
 return selected??(!network||network.network?"copy":"link");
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

export type ProjectPhase="idle"|"starting"|"running"|"committing";
export function projectCloseAction(phase:ProjectPhase) {
 if(phase==="starting"||phase==="committing")return "blocked";
 return phase==="running"?"cancel":"close";
}

type ProjectJobStatus={done:boolean;committing:boolean;error:{code:string}|null};

/** A cancellation request can race completion. Read the outcome before
 * clearing the finished job, including when the user asked to cancel. */
export async function followProjectJob<Status extends ProjectJobStatus>(
 api:{status:()=>Promise<Status>;cancel:(clearFinished?:boolean)=>Promise<boolean>},
 {active,cancelRequested,onCommitting,onCancelError,wait}:{
  active:()=>boolean;
  cancelRequested:()=>boolean;
  onCommitting:(committing:boolean)=>void;
  onCancelError:(error:unknown)=>void;
  wait:()=>Promise<unknown>;
 },
):Promise<Status|null> {
 let cancelSent=false;
 while(active()){
  const status=await api.status();
  if(!active())return null;
  if(status.done){
   try{await api.cancel();}catch(error){onCancelError(error);}
   return status;
  }
  onCommitting(status.committing);
  if(!status.committing&&!cancelSent&&cancelRequested()){
   try{
    await api.cancel(false);
    cancelSent=true;
   }catch(error){onCancelError(error);}
  }
  await wait();
 }
 return null;
}
