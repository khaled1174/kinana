import type { ReactNode } from "react";
import { asError } from "../bridge";
import type { Text } from "../i18n";
import { useOnDemand, type OnDemand } from "../lib/on-demand";
import { ErrorNotice } from "./common";
/** Shows a part that loads on demand: `loading` until it is ready, or the reason it could not load. */
export function WhenLoaded<T>({part,loading,t,children}:{part:OnDemand<T>;loading:ReactNode;t:Text;children:(value:T)=>ReactNode}) {
  const {value,error}=useOnDemand(part);
  if(value!==undefined)return children(value);
  return error===undefined?loading:<ErrorNotice error={asError(error)} t={t}/>;
}
