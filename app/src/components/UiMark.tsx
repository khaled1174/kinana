import { Fragment } from "react";
import { ArrowLeft, ArrowRight, Check, ChevronRight, Dot, Plus } from "lucide-react";

const marks = {"·":Dot, "✓":Check, "←":ArrowLeft, "→":ArrowRight, "›":ChevronRight, "+":Plus};

// Each mark keeps the drawing's own horizontal extent plus one stroke unit on
// each side, at the same scale as a 24-unit Lucide icon in a 1em box. A full
// 1em box around the small dot or chevron read as a doubled space beside the
// single spaces written around it (owner review of the Mac gallery, 2026-11-27).
export const markBoxes: Record<keyof typeof marks, readonly [number, number]> = {
  "·": [9, 6], "›": [7, 10], "←": [3, 18], "→": [3, 18], "+": [3, 18], "✓": [2, 20],
};

export function UiMark({symbol="·"}:{symbol?:keyof typeof marks}) {
  const Icon=marks[symbol];
  const [x,width]=markBoxes[symbol];
  // Inline size: container rules such as `.preview-label svg` size ordinary
  // icons and must not turn a mark back into a square.
  return <Icon className="ui-mark" data-ui-symbol={symbol} aria-hidden="true"
    viewBox={`${x} 0 ${width} 24`} style={{width:`${width/24}em`,height:"1em"}}/>;
}

// Only static interface copy is passed here. Skill names and file contents
// can contain the same characters and must keep their original spelling.
export function MarkedLabel({text}:{text:string}) {
  return <>{text.split(/([·✓←→›])/u).map((part,index)=>
    Object.hasOwn(marks,part) ? <UiMark key={index} symbol={part as keyof typeof marks}/> : part
  )}</>;
}

export function SkillPairNames({names}:{names:string[]}) {
  return <>{names.map((name,index)=><Fragment key={index}>
    {index>0&&<> <UiMark symbol="+"/> </>}{name}
  </Fragment>)}</>;
}
