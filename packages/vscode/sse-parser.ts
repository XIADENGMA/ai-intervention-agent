export const SSE_MAX_BUFFER_CHARS = 1024 * 1024;

export interface SseEvent {
  id: string | null;
  type: string | null;
  data: string;
}

export class SseBufferOverflowError extends Error {
  readonly limit: number;

  constructor(limit: number) {
    super(`SSE buffer exceeded ${limit} characters`);
    this.name = "SseBufferOverflowError";
    this.limit = limit;
  }
}

const BYTE_ORDER_MARK = "\uFEFF";

export class SseParser {
  private tail = "";
  private atStreamStart = true;
  private skipLineFeed = false;
  private pendingId: string | null = null;
  private pendingType: string | null = null;
  private pendingData: string[] = [];
  private pendingChars = 0;

  constructor(
    private readonly onEvent: (event: SseEvent) => void,
    private readonly maxChars: number = SSE_MAX_BUFFER_CHARS,
  ) {}

  push(chunk: string): void {
    let text = chunk;
    if (text.length === 0) return;
    if (this.atStreamStart) {
      this.atStreamStart = false;
      // A byte order mark at the very start is not part of the stream (the UTF-8 decode of the
      // spec drops it), so it is dropped here too.
      if (text.startsWith(BYTE_ORDER_MARK)) text = text.slice(1);
    }
    if (this.skipLineFeed) {
      // The previous chunk ended with CR: that CR already ended its line. A LF now at the start
      // is the second half of that CRLF, not an empty line.
      this.skipLineFeed = false;
      if (text.startsWith("\n")) text = text.slice(1);
    }
    // A line ends with CRLF, LF or a lone CR (WHATWG HTML, "Server-sent events", "Parsing an
    // event stream"). A proxy or a hand-written server may frame with CRLF: splitting on LF alone
    // left a CR at the end of every line and never saw the empty line between two events.
    let start = 0;
    for (let index = 0; index < text.length; index += 1) {
      const code = text.charCodeAt(index);
      if (code !== 10 && code !== 13) continue;
      const piece = text.slice(start, index);
      const line = this.tail.length > 0 ? this.tail + piece : piece;
      this.tail = "";
      this.consumeLine(line);
      if (code === 13) {
        if (index + 1 === text.length) this.skipLineFeed = true;
        else if (text.charCodeAt(index + 1) === 10) index += 1;
      }
      start = index + 1;
    }
    if (start < text.length) {
      const rest = start === 0 ? text : text.slice(start);
      if (this.tail.length + rest.length > this.maxChars) {
        throw new SseBufferOverflowError(this.maxChars);
      }
      this.tail += rest;
    }
  }

  private consumeLine(line: string): void {
    if (line.length > this.maxChars) {
      throw new SseBufferOverflowError(this.maxChars);
    }
    if (line === "") {
      this.flush();
      return;
    }
    if (line.startsWith(":")) {
      return;
    }
    if (line.startsWith("id:")) {
      this.pendingId = line.slice(3).replace(/^\s+/, "");
      return;
    }
    if (line.startsWith("event:")) {
      this.pendingType = line.slice(6).replace(/^\s+/, "");
      return;
    }
    if (line.startsWith("data:")) {
      const value = line.slice(5).replace(/^\s/, "");
      this.pendingChars += value.length;
      if (this.pendingChars > this.maxChars) {
        throw new SseBufferOverflowError(this.maxChars);
      }
      this.pendingData.push(value);
    }
  }

  private flush(): void {
    if (
      this.pendingData.length === 0 &&
      this.pendingType === null &&
      this.pendingId === null
    ) {
      return;
    }
    const event: SseEvent = {
      id: this.pendingId,
      type: this.pendingType,
      data: this.pendingData.join("\n"),
    };
    this.pendingId = null;
    this.pendingType = null;
    this.pendingData = [];
    this.pendingChars = 0;
    this.onEvent(event);
  }
}
