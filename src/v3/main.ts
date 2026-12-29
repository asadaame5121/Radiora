import { mount } from "svelte";
import "../ui/styles.css";
import { BlockBodyEditController } from "./block_body_edit_controller.svelte.ts";
import { SavedOutlineController } from "./saved_outline_controller.svelte.ts";
import SavedOutlineScreen from "./SavedOutlineScreen.svelte";
import { createTauriWorkspaceAdapter } from "./tauri_workspace_adapter.ts";

/** Composition root of the v3 page: Tauri adapter → controllers → screen. */
const target = document.getElementById("app");
if (!target) throw new Error("#app mount target was not found.");
const adapter = createTauriWorkspaceAdapter();
const controller = new SavedOutlineController(adapter);
const editing = new BlockBodyEditController(adapter, controller);
mount(SavedOutlineScreen, { target, props: { controller, editing } });
