// The number of agent calls in a fake agent's trace: one JSON line per
// call. Blank lines are not calls, so an empty trace counts zero (review
// 0.7, item 49: `trim().split('\n')` counted an empty trace as one call).
export function traceCalls(text){return text.split('\n').filter(line=>line.trim()).length;}
