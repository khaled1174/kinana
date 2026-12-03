import { UiMark } from "./UiMark";
import { AlertCircle, Inbox } from "lucide-react";
import { Alert, AlertTitle, AlertDescription } from "./ui/alert";
import { Empty, EmptyHeader, EmptyTitle, EmptyDescription, EmptyMedia } from "./ui/empty";
import { Select, SelectTrigger, SelectValue, SelectContent, SelectGroup, SelectItem } from "./ui/select";
import type { CoreError } from "../bridge";
import {errorText,errorDetail} from "../reasons";
import {visibleName} from "../lib/paths";
import type { Text } from "../i18n";
import { categoryLabel as categoryText, labelFor as labelText, taxonomyLabel as taxonomyText } from "../lib/presentation";
export function ErrorNotice({error,t,details=true}:{error:CoreError;t:Text;details?:boolean}) {const detail=details?errorDetail(error):null;return <Alert variant="destructive" data-testid="error"><AlertCircle/><AlertTitle>{t.error}{" "}<UiMark/>{" "}<bdi>{error.code}</bdi></AlertTitle><AlertDescription><p dir="auto">{errorText(error,t.locale)}</p>{detail&&<details className="scan-error-details" data-testid="error-details"><summary>{t.locale==="ar"?"التفاصيل التقنية":"Technical details"}</summary><p dir="ltr"><bdi>{visibleName(detail)}</bdi></p></details>}</AlertDescription></Alert>;}
export function EmptyNotice({title,body,children,testId}:{title:string;body?:string;children?:React.ReactNode;testId?:string}) {return <Empty data-testid={testId}><EmptyHeader><EmptyMedia variant="icon"><Inbox/></EmptyMedia><EmptyTitle>{title}</EmptyTitle>{body&&<EmptyDescription>{body}</EmptyDescription>}</EmptyHeader>{children}</Empty>;}
export function Choice({label,value,options,onChange,testId,disabled}:{label:string;value:string;options:{value:string;label:string;disabled?:boolean}[];onChange:(value:string)=>void;testId?:string;disabled?:boolean}) {
  return <Select value={value} onValueChange={onChange} disabled={disabled}><SelectTrigger aria-label={label} data-testid={testId}><SelectValue/></SelectTrigger><SelectContent><SelectGroup>{options.map(option=><SelectItem key={option.value} value={option.value} disabled={option.disabled} data-testid={testId?`${testId}-${option.value}`:undefined}>{option.label}</SelectItem>)}</SelectGroup></SelectContent></Select>;
}
export function labelFor(t:Text,value:string) {return labelText(t,value);}
export function categoryLabel(t:Text,name:string) {return categoryText(t,name);}
export function taxonomyLabel(t:Text,kind:"categories"|"stacks"|"stages",value:string) {return taxonomyText(t,kind,value);}
