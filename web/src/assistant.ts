import { call } from './engine';
import { availableAction, describeActions, type EditorAction } from './assistant-actions';
import { assistantImageCommand, type AssistantImage } from './assistant-image';
import editorTools from '../../assistant/tools/editor.json';
export type { EditorAction } from './assistant-actions';
import { contextCommand, toolCommand, toolResult, readTools, sheetAfterCommand, type Command, type Selection } from './assistant-context';
import { t, language } from './i18n';
import { icon } from './icons';
import docTools from '../../assistant/tools/document.json';
import sheetTools from '../../assistant/tools/spreadsheet.json';
import { validate } from '../../assistant/eval/lib/schema.mjs';

type Kind = 'document' | 'spreadsheet';
type FileOptions = {
  actions: () => EditorAction[];
  kind: Kind;
  start: () => Promise<{ draft: number; version: number; sheet?: number; selection: Selection }>;
  commit: (commands: Command[], version: number, signal: AbortSignal) => Promise<void>;
};
type SurfaceOptions = {
  kind: 'presentation'|'pdf'|'image'|'scan'|'labels'|'signatures'|'document_view'|'spreadsheet_view';
  actions: () => EditorAction[];
  snapshot: () => unknown;
};
type ModelCommand = {id:string; name:string; args:Record<string,unknown>; asset?:AssistantImage;
  assetError?:string; imageResults?:{asset_id:string;title:string;source:string}[]};
type Reply = { continuation?: string; commands?: ModelCommand[];
  text?:string; refused?:boolean; error?:string; sitekey?:string };
function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = '') {
  const node = document.createElement(tag); node.textContent = text; return node;
}
function stored(key: string) { try { return localStorage.getItem(key); } catch { return null; } }
function store(key: string,value: string|null) { try { if(value===null)localStorage.removeItem(key);else localStorage.setItem(key,value); } catch { /* tab-only consent */ } }
const idKey = 'off42.assistant.id';
const tabOnlyConsents = new Set<string>();
// The Worker scopes this browser ID to its own UTC day. Read and initialize it
// under an origin-wide lock, even when two editors send their first request at once.
async function spendingId(signal: AbortSignal): Promise<string|null> {
  if (!navigator.locks) return null;
  try {
    return await navigator.locks.request(idKey, {signal}, () => {
      const existing = localStorage.getItem(idKey);
      if (existing) return existing;
      const id = crypto.randomUUID();
      localStorage.setItem(idKey, id);
      return id;
    });
  } catch {
    signal.throwIfAborted();
    return null; // The Worker uses the daily network hash when storage is unavailable.
  }
}
async function api(signal: AbortSignal, body?: object): Promise<Reply> {
  const result = await fetch('/api/assistant',{method:body?'POST':'GET',signal,cache:'no-store',
    ...(body?{headers:{'Content-Type':'application/json'}, body:JSON.stringify(body)}:{})});
  const data: Reply = await result.json();
  if(!result.ok) throw new Error(['limit','session'].includes(data.error??'')?'ai.'+data.error:'ai.error');
  return data;
}

function challenge(host: HTMLElement,key: string,signal: AbortSignal): Promise<string> {
  signal.throwIfAborted();
  return new Promise((resolve,reject)=>{
    const frame=element('iframe');
    frame.title='Cloudflare Turnstile';
    frame.src='/app/challenge/?'+new URLSearchParams({key,lang:language});
    const cleanup=()=>{window.removeEventListener('message',message);signal.removeEventListener('abort',abort);clearTimeout(timer);frame.remove();};
    const abort=()=>{cleanup();reject(new Error('ai.error'));};
    const message=(event: MessageEvent)=>{
      if(event.source!==frame.contentWindow||event.origin!==location.origin||typeof event.data?.off42Challenge!=='string')return;
      const token=event.data.off42Challenge;cleanup();
      if(token)resolve(token);else reject(new Error('ai.error'));
    };
    const timer=setTimeout(abort,120000);
    window.addEventListener('message',message);signal.addEventListener('abort',abort,{once:true});
    host.replaceChildren(frame);
  });
}

export const fileAssistant = (options: FileOptions) => chatPanel(options);
export const surfaceAssistant = (options: SurfaceOptions) => chatPanel(options);

function chatPanel(options: FileOptions | SurfaceOptions) {
  const consentKey = options.kind === 'scan' ? 'off42.assistant.scan.consent.v1' : 'off42.assistant.consent.v2';
  const hasConsent = () => tabOnlyConsents.has(consentKey) || stored(consentKey)==='yes';
  let active: AbortController | undefined;
  let session = crypto.randomUUID();
  let messages = 0;
  const history: { user: string; assistant: string }[] = [];
  const host = element('div');
  host.className = 'assistant-chat';
  host.dataset.kind = options.kind;

  const dialog = element('dialog');
  dialog.className = 'assistant-dialog';
  dialog.id = 'assistant-' + session;
  dialog.setAttribute('aria-label', t('ai.title'));
  const launcher = element('button');
  launcher.className = 'assistant-launcher';
  launcher.title = t('ai.title');
  launcher.setAttribute('aria-label', t('ai.title'));
  launcher.setAttribute('aria-controls', dialog.id);
  launcher.setAttribute('aria-expanded', 'false');
  launcher.setAttribute('aria-haspopup', 'dialog');
  launcher.append(icon('chat'));

  const heading = element('h2', t('ai.title'));
  const close = element('button');
  close.className = 'icon-button';
  close.title = t('ai.stop');
  close.setAttribute('aria-label', t('ai.stop'));
  close.append(icon('close'));
  const header = element('header');
  header.append(heading, close);

  const policy = element('p', options.kind === 'scan' ? t('ai.scanConsent') : t('ai.consent') + ' ' + t('ai.imagePrivacy'));
  const agree = element('button', t('ai.agree'));
  agree.className = 'pill-button';
  const consent = element('div');
  consent.className = 'assistant-consent';
  consent.append(policy, agree);

  const log = element('div');
  log.className = 'assistant-transcript';
  log.setAttribute('role', 'log');
  log.setAttribute('aria-label', t('ai.title'));
  log.setAttribute('aria-live', 'off'); // Replies announce updates through their status element.
  log.tabIndex = 0;
  const widget = element('div');
  widget.className = 'assistant-verification';
  const prompt = element('textarea');
  prompt.placeholder = t('ai.placeholder');
  prompt.setAttribute('aria-label', prompt.placeholder);
  prompt.rows = 2;
  prompt.maxLength = 2000;
  prompt.dir = 'auto';
  const send = element('button', t('ai.send'));
  send.type = 'submit';
  send.className = 'pill-button';
  const revoke = element('button', t('ai.revoke'));
  revoke.type = 'button';
  revoke.className = 'text-button';
  const actions = element('div');
  actions.className = 'assistant-actions';
  actions.append(revoke, send);
  const form = element('form');
  form.append(prompt, actions);
  dialog.append(header, consent, log, widget, form);
  host.append(launcher, dialog);

  function display() {
    consent.hidden = hasConsent();
    form.hidden = !consent.hidden;
  }
  function focusInput() {
    (hasConsent() ? prompt : agree).focus({ preventScroll: true });
  }
  function hide() {
    active?.abort();
    dialog.close();
    launcher.setAttribute('aria-expanded', 'false');
    launcher.focus({ preventScroll: true });
  }
  launcher.onclick = () => {
    if (dialog.open) return hide();
    display();
    dialog.show();
    launcher.setAttribute('aria-expanded', 'true');
    focusInput();
    log.scrollTop = log.scrollHeight;
  };
  close.onclick = hide;
  dialog.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !event.isComposing) {
      event.preventDefault();
      hide();
    }
  });
  prompt.addEventListener('keydown', event => {
    if (event.key === 'Enter' && !event.isComposing && !event.shiftKey) {
      event.preventDefault();
      form.requestSubmit();
    }
  });
  agree.onclick = () => {
    store(consentKey, 'yes');
    if (stored(consentKey) !== 'yes') tabOnlyConsents.add(consentKey);
    window.dispatchEvent(new Event(consentKey));
    focusInput();
  };
  function refreshConsent() {
    if (!hasConsent()) {
      active?.abort();
      active = undefined;
      send.disabled = false;
      prompt.value = '';
      log.replaceChildren();
      history.length = 0;
      messages = 0;
      session = crypto.randomUUID();
    }
    display();
  }
  revoke.onclick = () => {
    tabOnlyConsents.delete(consentKey);
    store(consentKey, null);
    if (options.kind !== 'scan') store('off42.assistant.consent.v1', null);
    window.dispatchEvent(new Event(consentKey));
    focusInput();
  };
  function syncConsent(event: StorageEvent) {
    if (event.key !== consentKey && event.key !== null) return;
    tabOnlyConsents.delete(consentKey);
    refreshConsent();
  }
  window.addEventListener(consentKey, refreshConsent);
  window.addEventListener('storage', syncConsent);

  function addMessage(author: 'user' | 'assistant', text: string) {
    const message = element('div');
    message.className = 'assistant-message ' + author;
    const name = element('span', t(author === 'user' ? 'ai.you' : 'ai.title'));
    name.className = 'assistant-author';
    const content = element('p');
    content.dir = 'auto';
    if (author === 'assistant') content.setAttribute('role', 'status');
    message.append(name, content);
    log.append(message);
    content.textContent = text;
    log.scrollTop = log.scrollHeight;
    return content;
  }
  function remember(user: string, assistant: string) {
    history.push({ user, assistant: assistant.slice(0, 4000) });
    while (history.length > 4 || history.reduce((sum, pair) => sum + pair.user.length + pair.assistant.length, 0) > 6000) {
      history.shift();
    }
  }
  function showReply(output: HTMLElement, text: string) {
    const following = log.scrollHeight - log.clientHeight - log.scrollTop < 24;
    output.textContent = text;
    if (following) log.scrollTop = log.scrollHeight;
  }
  type ActionCall = { id:string; value?:string };
  function clickAction(output: HTMLElement, call: ActionCall, action: EditorAction) {
    const button = element('button', action.label);
    button.type = 'button';
    button.className = 'pill-button';
    button.onclick = async () => {
      try {
        button.disabled = true;
        // Resolve again so a button in an older message cannot use stale editor state.
        await availableAction(options.actions(), call.id).run(call.value);
        button.remove();
      } catch (error) {
        const status = element('span', error instanceof Error ? error.message : t('ai.error'));
        status.setAttribute('role','status');
        button.replaceWith(status);
      }
    };
    output.after(button);
  }

  async function run(question: string, signal: AbortSignal, output: HTMLElement) {
    if (messages >= 30) { messages=0; session=crypto.randomUUID(); throw new Error('ai.session'); }
    const file = 'start' in options ? options : undefined;
    const surface = 'snapshot' in options ? options : undefined;
    const target = await file?.start();
    let activeSheet = target?.sheet;
    const writes: Command[] = [];
    const deferred: ActionCall[] = [];
    let changed = false;
    const tools = [...(file?.kind==='document' ? docTools : file ? sheetTools : []), ...editorTools];
    try {
      signal.throwIfAborted();
      const {sitekey}=await api(signal);
      if(!sitekey) throw new Error('ai.error');
      const token=await challenge(widget,sitekey,signal);
      const context = target
        ? await call<string>('editApply',target.draft,JSON.stringify(contextCommand(target.selection,target.sheet)))
        : JSON.stringify(surface!.snapshot());
      if (context.length > 30000) throw new Error('ai.error');
      let request: object = {version:2, id:await spendingId(signal),session,kind:options.kind,context,
        prompt:question,challenge:token,...(history.length ? {history} : {})};
      messages++;
      for(let turn=0;turn<16;turn++){
        const reply=await api(signal,request);
        if(!reply.commands){
          if(typeof reply.text!=='string') throw new Error('ai.error');
          signal.throwIfAborted();
          if(!reply.refused){
            if(file && target && (writes.length || deferred.length)) {
              await file.commit(writes,target.version,signal);
              changed = writes.length>0;
            }
            for(const entry of deferred) {
              signal.throwIfAborted();
              const action=availableAction(options.actions(),entry.id);
              if(action.gesture) clickAction(output,entry,action);
              else { await action.run(entry.value); changed=true; }
            }
          }
          if(reply.refused && changed) throw new Error('ai.partial');
          return reply.text;
        }
        if(!reply.continuation || !reply.commands.length || reply.commands.length>24) throw new Error('ai.error');
        const results=[];
        for(const item of reply.commands){
          signal.throwIfAborted();
          const {name,args,id}=item;
          const spec=tools.find(tool=>tool.function.name===name);
          if(!spec||validate(spec.function.parameters,args).length) throw new Error('ai.error');
          let content:string, applied=false;
          try {
            if(name==='list_editor_actions') {
              content=JSON.stringify(describeActions(options.actions(),String(args.filter??''),Number(args.offset??0),reply.commands.length));
            } else if(name==='run_editor_action') {
              const action=availableAction(options.actions(),String(args.action));
              const value=typeof args.value==='string'?args.value:undefined;
              if(file || action.gesture) {
                deferred.push({id:action.id,value});
                content=JSON.stringify({status:action.gesture?'requires_user_click':'queued_after_file_edits',label:action.label});
              } else {
                const result=await action.run(value);
                signal.throwIfAborted();
                applied = !action.readOnly;
                changed ||= applied;
                const summary = {status:'done', result};
                const updated = JSON.stringify({...summary, state:surface!.snapshot()});
                const allowance = Math.floor(16000 / reply.commands.length);
                content = new TextEncoder().encode(updated).length <= allowance ? updated : JSON.stringify(summary);
              }
            } else if(name==='search_images') {
              if(item.assetError) throw new Error(item.assetError);
              content=JSON.stringify({images:item.imageResults??[]});
            } else {
              if(!target) throw new Error('This action is unavailable in the current view.');
              if(item.assetError) throw new Error(item.assetError);
              if(name==='insert_image'&&!item.asset) throw new Error('Image unavailable. Search for another illustration.');
              const command=name==='insert_image' ? await assistantImageCommand(args,item.asset!) : toolCommand(name,args,activeSheet);
              signal.throwIfAborted();
              content=await call<string>('editApply',target.draft,JSON.stringify(command));
              activeSheet=sheetAfterCommand(activeSheet,command,content);
              if(!readTools.has(name)){writes.push(command); applied=true;}
            }
          } catch(error) {
            signal.throwIfAborted();
            content=JSON.stringify({error:error instanceof Error ? error.message : 'Command failed'});
          }
          results.push({id,content:toolResult(content,reply.commands.length,applied)});
        }
        request={continuation:reply.continuation,results};
      }
      throw new Error('ai.error');
    } catch(error) {
      if (changed && !signal.aborted) throw new Error('ai.partial');
      throw error;
    } finally { if (target) await call('editClose',target.draft); }
  }
  form.onsubmit = async event => {
    event.preventDefault();
    const question = prompt.value.trim();
    if (!hasConsent() || active || !question) return;
    const task = new AbortController();
    active = task;
    send.disabled = true;
    prompt.value = '';
    prompt.focus();
    addMessage('user', question);
    const output = addMessage('assistant', t('ai.wait'));
    output.classList.add('pending');
    try {
      const answer = await run(question, task.signal, output);
      if (active !== task) return;
      showReply(output, answer);
      remember(question, answer);
    } catch (error) {
      if (active !== task) return;
      const key = error instanceof Error ? error.message : '';
      showReply(output, task.signal.aborted ? t('ai.cancelled') :
        t(['ai.session', 'ai.limit', 'ai.stale', 'ai.partial'].includes(key) ? key : 'ai.error'));
      output.classList.add('failed');
      if (!prompt.value) prompt.value = question;
    } finally {
      if (active === task) {
        output.classList.remove('pending');
        active = undefined;
        send.disabled = false;
      }
    }
  };
  return {
    element: host,
    dispose() {
      active?.abort();
      active = undefined;
      window.removeEventListener(consentKey, refreshConsent);
      window.removeEventListener('storage', syncConsent);
      host.remove();
    },
  };
}
