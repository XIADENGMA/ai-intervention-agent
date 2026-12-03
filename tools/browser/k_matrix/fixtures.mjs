// The data that the states of the matrix send to both servers: a Markdown prompt, three options,
// and two small pictures, drawn by code so that no binary file lives in the repository.

import { encodePng } from "./png.mjs";

// A picture of colour ramps with a frame and a diagonal, which shows a shift or a resize at once.
export function samplePng(width, height, tint = 0) {
  const data = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const at = (y * width + x) * 4;
      const edge = x < 4 || y < 4 || x >= width - 4 || y >= height - 4;
      const diagonal = Math.abs(x * height - y * width) < width * 2;
      data[at] = edge ? 30 : diagonal ? 255 : Math.round((x / width) * 200 + tint);
      data[at + 1] = edge ? 30 : diagonal ? 255 : Math.round((y / height) * 200);
      data[at + 2] = edge ? 30 : diagonal ? 255 : 160;
      data[at + 3] = 255;
    }
  }
  return encodePng({ width, height, data });
}

export const PROMPT_PICTURE = samplePng(320, 200, 0);
export const PASTED_PICTURE = samplePng(160, 120, 60);

// The prompt of the task state: a heading, a list, a code block, a link, a table and a picture.
// The picture points at the route that serves `prompt_images`, as the MCP process writes it.
export function markdownPrompt(taskId) {
  return [
    "# Release review",
    "",
    "Please read the **three points** below, then pick an option or write a reply.",
    "",
    "- The first point has `inline code`",
    "- The second point has a [link to the docs](https://example.com/docs)",
    "- The third point has *emphasis* and ~~a strike~~",
    "",
    "```js",
    "function greet(name) {",
    "  return `Hello, ${name}!`;",
    "}",
    "```",
    "",
    "| Name | Value |",
    "| --- | --- |",
    "| alpha | 1 |",
    "| beta | 2 |",
    "",
    `![Sample picture](/api/tasks/${taskId}/images/0)`,
    "",
  ].join("\n");
}

export const OPTIONS = ["Approve the change", "Request changes", "Ask me later"];
export const OPTION_DEFAULTS = [false, true, false];
