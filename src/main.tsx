import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { pressEnterOnce } from "./lib/confirm";
import { readPadsThroughMango } from "./lib/linuxPads";
import { prepareWebKit } from "./lib/webkit";
import "./index.css";

prepareWebKit();
readPadsThroughMango();
pressEnterOnce();

// The published app is no web page: reloaded, it lost sight of the install or the preparation
// going on behind it
if (import.meta.env.PROD) {
  window.addEventListener("keydown", (e) => {
    if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault();
  });
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
