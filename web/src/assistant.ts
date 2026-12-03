import { call } from './engine';
import { contextCommand, toolCommand, toolResult, readTools, type Command, type Selection } from './assistant-context';
import { t, language } from './i18n';
import { icon } from './icons';
import docTools from '../../assistant/tools/document.json';
import sheetTools from '../../assistant/tools/spreadsheet.json';
import { validate } from '../../assistant/eval/lib/schema.mjs';

type Kind = 'document' | 'spreadsheet';
type Options = {
  kind: Kind;
  start: () => Promise<{ draft: number; version: number; sheet?: number; selection: Selection }>;
  commit: (commands: Command[], version: number, signal: AbortSignal) => Promise<void>;
};
type Reply = { continuation?: string; commands?: {id:string; name:string; args:Record<string,unknown>}[];
  text?:string; refused?:boolean; error?:string; sitekey?:string };
function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = '') {
  const node = document.createElement(tag); node.textContent = text; return node;
}
function stored(key: string) { try { return localStorage.getItem(key); } catch { return null; } }
function store(key: string,value: string|null) { try { if(value===null)localStorage.removeItem(key);else localStorage.setItem(key,value); } catch { /* tab-only consent */ } }
const consentKey = 'off42.assistant.consent.v1';
const idKey = 'off42.assistant.id';
let tabOnlyConsent = false;
const hasConsent = () => tabOnlyConsent || stored(consentKey)==='yes';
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

export function fileAssistant(options: Options) {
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

  const policy = element('p', t('ai.consent'));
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
    tabOnlyConsent = stored(consentKey) !== 'yes';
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
    tabOnlyConsent = false;
    store(consentKey, null);
    window.dispatchEvent(new Event(consentKey));
    focusInput();
  };
  function syncConsent(event: StorageEvent) {
    if (event.key !== consentKey && event.key !== null) return;
    tabOnlyConsent = false;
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
  async function run(question: string, signal: AbortSignal) {
    if(messages>=30) {messages=0;session=crypto.randomUUID();throw new Error('ai.session');}
    // The editor stays interactive while the challenge and the model are running.
    // Capture the target now, so a later selection cannot redirect the requested edit.
    const {draft,version,sheet,selection}=await options.start();
    try {
      signal.throwIfAborted();
      const {sitekey}=await api(signal);if(!sitekey)throw new Error('ai.error');
      const token=await challenge(widget,sitekey,signal);
      const context=await call<string>('editApply',draft,JSON.stringify(contextCommand(selection,sheet)));
      let request: object={id:await spendingId(signal),session,kind:options.kind,context,prompt:question,challenge:token,
        ...(history.length ? { history } : {})};
      messages++;
      const writes: Command[]=[];
      for(let turn=0;turn<8;turn++){
        const reply=await api(signal,request);
        if(!reply.commands){
          if(typeof reply.text!=='string')throw new Error('ai.error');
          signal.throwIfAborted();
          if(!reply.refused && writes.length)await options.commit(writes,version,signal);
          return reply.text;
        }
        if(!reply.continuation || !reply.commands.length || reply.commands.length>24)throw new Error('ai.error');
        const results=[];
        for(const {name,args,id} of reply.commands){
          signal.throwIfAborted();
          const spec=(options.kind==='document'?docTools:sheetTools).find(x=>x.function.name===name);
          if(!spec||validate(spec.function.parameters,args).length)throw new Error('ai.error');
          const command=toolCommand(name,args,sheet);
          let content;
          let applied=false;
          try {
            content=await call<string>('editApply',draft,JSON.stringify(command));
            if(!readTools.has(name)){writes.push(command);applied=true;}
          } catch(error) {content=JSON.stringify({error:error instanceof Error?error.message:'Command failed'});}
          results.push({id,content:toolResult(content,reply.commands.length,applied)});
        }
        request={continuation:reply.continuation,results};
      }
      throw new Error('ai.error');
    } finally {await call('editClose',draft);}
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
      const answer = await run(question, task.signal);
      if (active !== task) return;
      showReply(output, answer);
      remember(question, answer);
    } catch (error) {
      if (active !== task) return;
      const key = error instanceof Error ? error.message : '';
      showReply(output, task.signal.aborted ? t('ai.cancelled') :
        t(['ai.session', 'ai.limit', 'ai.stale'].includes(key) ? key : 'ai.error'));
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
