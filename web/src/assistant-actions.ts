/** Bound editor commands. Callers can invoke only an action supplied by the active view. */
export type EditorAction = {
  id: string;
  label: string;
  run: (value?: string) => unknown;
  value?: string;
  gesture?: boolean;
  readOnly?: boolean;
  disabled?: boolean;
};

export function describeActions(actions: EditorAction[], filter: string, offset: number, calls: number) {
  const text = filter.trim().toLocaleLowerCase();
  const available = actions.filter(action => !action.disabled &&
    (!text || (action.id + ' ' + action.label).toLocaleLowerCase().includes(text)));
  const page: {id:string; label:string; value?:string; user_click?:boolean}[] = [];
  const encoder = new TextEncoder();
  // Leave space for the outer object, continuation offset and separators.
  let remaining = Math.floor(16000 / calls) - 80;
  for (const {id, label, value, gesture} of available.slice(offset, offset + 40)) {
    const item = {id, label, ...(value && {value}), ...(gesture && {user_click:true})};
    const size = encoder.encode(JSON.stringify(item)).length + 1;
    if (size > remaining) {
      if (!page.length) page.push({...item, value:'Request this action by ID in a separate list call for its parameters.'});
      break;
    }
    page.push(item);
    remaining -= size;
  }
  const next = offset + page.length;
  return {actions:page, next_offset:next < available.length ? next : null};
}

export function availableAction(actions: EditorAction[], id: string) {
  const action = actions.find(candidate => candidate.id === id && !candidate.disabled);
  if (!action) throw new Error('Action unavailable in the current editor. List actions again.');
  return action;
}
