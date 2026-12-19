import React from "react";
import ReactDOM from "react-dom/client";
import "./index.css";
import App from "./App";
import Overlay from "./Overlay";

const isOverlay = new URLSearchParams(window.location.search).get("window") === "overlay";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isOverlay ? <Overlay /> : <App />}
  </React.StrictMode>
);
