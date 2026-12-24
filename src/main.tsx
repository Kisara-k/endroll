// First, so that the order of the style layers is set before any view brings its own rules.
import "./styles.css";
import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { appearance } from "./appearance";
import { AppearanceProvider } from "./theme-kit/ui/AppearanceProvider";
import { Toasts } from "./theme-kit/ui/Toasts";
import { Tooltips } from "./theme-kit/ui/Tooltips";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <AppearanceProvider appearance={appearance}>
      <App />
      <Toasts />
      <Tooltips />
    </AppearanceProvider>
  </React.StrictMode>,
);
