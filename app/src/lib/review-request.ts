// The launch alerts (the app moved, older audit rules) ask Settings to open
// a review preview by raising a counter in App. Settings unmounts on every
// page change, so App also keeps how many requests were opened: each request
// opens its review once, and coming back to Settings does not reopen it
// (review 29).
export function reviewRequested(requested:number,opened:number):boolean{
 return requested>opened;
}
