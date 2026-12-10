import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import App from "./App";
import Titlebar from "./components/Titlebar";

const view = new URLSearchParams(window.location.search).get("view");

createRoot(document.getElementById("root")!).render(
  <StrictMode>{view === "titlebar" ? <Titlebar /> : <App />}</StrictMode>
);
