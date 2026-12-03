import type {CoreError} from "../bridge";

export type SettingsJobStatus={done:boolean;committed:boolean;committing:boolean;error:CoreError|null};
export type SettingsJobApi={status:()=>Promise<SettingsJobStatus>;cancel:()=>Promise<boolean>};

/** Polls a started settings job until it finishes, then clears it. The job
 * is followed to the end even when its dialog went away during the save
 * (owner's note X4): `attached` then says false, and the caller hands the
 * outcome to App, which refreshes the screens or shows the error. */
export async function followSettingsJob(api:SettingsJobApi,{attached,wait,onStatus}:{attached:()=>boolean;wait:()=>Promise<unknown>;onStatus?:(status:SettingsJobStatus)=>void}):Promise<{status:SettingsJobStatus;attached:boolean}>{
 for(;;){
  const status=await api.status();
  if(attached())onStatus?.(status);
  if(status.done){await api.cancel();return {status,attached:attached()};}
  await wait();
 }
}
