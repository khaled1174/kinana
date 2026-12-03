import type {CoreError} from "../bridge";

export type SourceJobStatus={done:boolean;committing:boolean;report:unknown;error:CoreError|null};
export type SourceJobApi={status:()=>Promise<SourceJobStatus>;cancel:()=>Promise<boolean>};
export type SourceJobOutcome={cancelled:true}|{cancelled:false;status:SourceJobStatus;cancelRefused:boolean};

/** Polls a started source job and sends the dialog's cancel request from the
 * same loop. A cancel the engine refuses (the update is already being saved)
 * does not stop following (0.7 item 24): the job is followed to its outcome,
 * so a committed update still refreshes the vault and closes the dialog.
 * Returns null only when the dialog went away. */
export async function followSourceJob(api:SourceJobApi,{active,cancelRequested,wait,onStatus}:{active:()=>boolean;cancelRequested:()=>boolean;wait:()=>Promise<unknown>;onStatus?:(status:SourceJobStatus)=>void}):Promise<SourceJobOutcome|null>{
 let refused=false;
 while(active()){
  const status=await api.status();
  if(!active())return null;
  onStatus?.(status);
  if(status.done){await api.cancel();return {cancelled:false,status,cancelRefused:refused};}
  if(cancelRequested()&&!refused){if(await api.cancel())return {cancelled:true};refused=true;}
  await wait();
 }
 return null;
}
