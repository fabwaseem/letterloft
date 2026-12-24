// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { QueryClientProvider } from "@tanstack/react-query";
import { createRoot } from "react-dom/client";
import { App } from "./features/shell/App";
import { client } from "./lib/actions";
import "./styles/app.css";

// The page's own menu has nothing to offer here, except where text can be edited or copied.
document.addEventListener("contextmenu", (e) => {
  const t = e.target as Element | null;
  if (!t?.closest("input, textarea, .selectable")) e.preventDefault();
});

const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );
