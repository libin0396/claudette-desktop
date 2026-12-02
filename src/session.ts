type Json = Record<string, unknown>;
const obj = (x: unknown): Json => x !== null && typeof x === "object" && !Array.isArray(x) ? x as Json : {};
const string = (x: unknown): string => typeof x === "string" ? x : "";
const array = (x: unknown): unknown[] => Array.isArray(x) ? x : [];
const display = (x: unknown) => typeof x === "string" ? x : JSON.stringify(x, null, 2) ?? "";

export type BridgeEvent = { tabId: string; event: Json };
export type Backend = {
  subscribe: (handler: (event: BridgeEvent) => void) => Promise<() => void>;
  chooseDirectory: () => Promise<string | null>;
  call: (name: string, args?: Json) => Promise<unknown>;
};

export type Item =
  | { kind: "user" | "assistant" | "notice"; id: string; text: string }
  | { kind: "tool"; id: string; name: string; input: string; output?: string }
  | { kind: "approval"; id: string; name: string; input: string; active: boolean };

export type State = { tab: string; ready: boolean; busy: boolean; status: string; stream: string; items: Item[] };
export const initial: State = { tab: "", ready: false, busy: false, status: "未连接", stream: "", items: [] };

function upsert(state: State, item: Item): State {
  const has = state.items.some(i => i.id === item.id);
  return { ...state, items: has ? state.items.map(i => i.id === item.id ? item : i) : [...state.items, item] };
}

function tool(state: State, block: Json, id: string): State {
  const key = string(block.id) || id;
  const existing = state.items.find(i => i.id === key);
  return upsert(state, { kind: "tool", id: key, name: string(block.name) || "Tool", input: display(block.input),
    output: existing?.kind === "tool" ? existing.output : undefined });
}

function expire(state: State, id?: string): State {
  return { ...state, items: state.items.map(i => i.kind === "approval" && (id === undefined || i.id === id)
    ? { ...i, active: false } : i) };
}

export function receive(state: State, { tabId, event }: BridgeEvent): State {
  if (tabId !== state.tab) return state;
  if (event.kind === "exit") return expire({ ...state, tab: "", ready: false, busy: false, status: "已断开" });
  if (event.kind === "error" || event.kind === "diagnostic") {
    const text = string(event.text);
    if (text.includes("session waits while claudette reconnects")) return { ...state, status: "SSH 重连中" };
    if (text.includes("reconnected to ")) return { ...state, status: "已重连" };
    return { ...state, items: [...state.items, { id: crypto.randomUUID(), kind: "notice", text }] };
  }
  const f = obj(event.frame);
  switch (f.type) {
    case "control_response": {
      const r = obj(f.response);
      if (r.request_id !== "claudee-init") return state;
      return r.subtype === "success" ? { ...state, ready: true, status: "已连接" }
        : { ...state, status: "会话初始化失败" };
    }
    case "system":
      return f.subtype === "init" ? { ...state, status: "会话已启动" } : state;
    case "stream_event": {
      const evt = obj(f.event);
      if (evt.type === "message_start") return { ...state, stream: string(obj(evt.message).id) || crypto.randomUUID() };
      if (evt.type === "content_block_start" && obj(evt.content_block).type === "tool_use")
        return tool(state, obj(evt.content_block), crypto.randomUUID());
      const delta = obj(evt.delta);
      if (evt.type !== "content_block_delta" || delta.type !== "text_delta") return state;
      const id = state.stream || crypto.randomUUID();
      const item = state.items.find(i => i.id === id);
      const text = (item?.kind === "assistant" ? item.text : "") + string(delta.text);
      return upsert({ ...state, stream: id }, { kind: "assistant", id, text });
    }
    case "assistant": {
      const msg = obj(f.message);
      const id = string(msg.id) || state.stream || crypto.randomUUID();
      const source = array(msg.content).map(obj);
      const text = source.filter(b => b.type === "text").map(b => string(b.text)).join("\n\n");
      let next = text ? upsert(state, { kind: "assistant", id, text }) : state;
      for (const block of source.filter(b => b.type === "tool_use")) next = tool(next, block, crypto.randomUUID());
      return next;
    }
    case "user":
      return array(obj(f.message).content).map(obj).filter(b => b.type === "tool_result")
        .reduce<State>((next, block) => {
          const id = string(block.tool_use_id);
          const existing = next.items.find(i => i.id === id);
          return existing?.kind === "tool" ? upsert(next, { ...existing, output: display(block.content) }) : next;
        }, state);
    case "control_request": {
      const request = obj(f.request);
      if (request.subtype !== "can_use_tool") return state;
      return upsert(state, { kind: "approval", id: string(f.request_id), name: string(request.tool_name),
        input: display(request.input), active: true });
    }
    case "control_cancel_request": return expire(state, string(f.request_id));
    case "result": {
      const next = expire({ ...state, busy: false, stream: "", status: state.ready ? "已连接" : state.status });
      return f.is_error || string(f.subtype).startsWith("error")
        ? { ...next, items: [...next.items, { kind: "notice", id: crypto.randomUUID(), text: display(f.errors ?? f.result ?? f.subtype) }] }
        : next;
    }
    default: return state;
  }
}
