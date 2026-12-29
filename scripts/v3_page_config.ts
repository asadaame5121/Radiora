/**
 * Tauri config that opens the v3 page (`v3.html`) instead of the mock shell. Passed as
 * `TAURI_CONFIG`; tauri-build merges it over tauri.conf.json, replacing the whole windows array.
 */
export const V3_PAGE_CONFIG = {
	app: {
		windows: [
			{
				label: "main",
				title: "Radiora v3",
				url: "v3.html",
				width: 1280,
				height: 800,
				minWidth: 640,
				minHeight: 480,
			},
		],
	},
};
