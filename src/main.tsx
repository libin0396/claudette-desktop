import { StrictMode } from "react";
import "highlight.js/styles/github.css";
import "./styles.css";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { App } from "./App";
import type { Backend, BridgeEvent } from "./session";

const backend: Backend = {
  subscribe: callback => listen<BridgeEvent>("session:event", event => callback(event.payload)),
  chooseDirectory: () => open({ title: "选取本机项目", directory: true, multiple: false }),
  call: (name, args) => invoke(name, args),
};
createRoot(document.getElementById("root")!).render(<StrictMode><App backend={isTauri() ? backend : undefined} /></StrictMode>);
