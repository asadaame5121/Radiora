import { mount } from "svelte";
import "../ui/styles.css";
import { SavedOutlineController } from "./saved_outline_controller.svelte.ts";
import SavedOutlineScreen from "./SavedOutlineScreen.svelte";
import { createTauriSavedWorkspaceAdapter } from "./tauri_saved_workspace_adapter.ts";

/** Composition root of the v3 page: Tauri adapter → controller → screen. */
const target = document.getElementById("app");
if (!target) throw new Error("#app mount target was not found.");
const controller = new SavedOutlineController(createTauriSavedWorkspaceAdapter());
mount(SavedOutlineScreen, { target, props: { controller } });
