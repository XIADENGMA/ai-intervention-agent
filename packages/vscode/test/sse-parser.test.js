const assert = require('assert')
const { SSE_MAX_BUFFER_CHARS, SseBufferOverflowError, SseParser } = require('../dist/sse-parser')

function legacyParse(stream, chunkSizes) {
  const events = []
  let buffer = ''
  let pendingId = null
  let pendingType = null
  let pendingDataLines = []
  const flush = () => {
    if (pendingDataLines.length === 0 && pendingType === null && pendingId === null) return
    events.push({ id: pendingId, type: pendingType, data: pendingDataLines.join('\n') })
    pendingId = null
    pendingType = null
    pendingDataLines = []
  }
  let offset = 0
  let sizeIndex = 0
  while (offset < stream.length) {
    const size = chunkSizes[sizeIndex % chunkSizes.length]
    sizeIndex += 1
    const chunk = stream.slice(offset, offset + size)
    offset += size
    buffer += chunk
    const lines = buffer.split('\n')
    buffer = lines.pop() || ''
    for (const line of lines) {
      if (line === '') {
        flush()
        continue
      }
      if (line.startsWith(':')) continue
      if (line.startsWith('id:')) {
        pendingId = line.slice(3).replace(/^\s+/, '')
        continue
      }
      if (line.startsWith('event:')) {
        pendingType = line.slice(6).replace(/^\s+/, '')
        continue
      }
      if (line.startsWith('data:')) {
        pendingDataLines.push(line.slice(5).replace(/^\s/, ''))
        continue
      }
    }
  }
  return events
}

function parseWith(stream, chunkSizes, maxChars) {
  const events = []
  const parser = new SseParser(ev => events.push(ev), maxChars)
  let offset = 0
  let sizeIndex = 0
  while (offset < stream.length) {
    const size = chunkSizes[sizeIndex % chunkSizes.length]
    sizeIndex += 1
    parser.push(stream.slice(offset, offset + size))
    offset += size
  }
  return events
}

function mulberry32(seed) {
  let a = seed
  return () => {
    a |= 0
    a = (a + 0x6d2b79f5) | 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

function randomStream(rand, eventCount) {
  const pieces = []
  const types = ['task_changed', 'heartbeat', 'config_changed', 'gap_warning', 'weird', '']
  for (let i = 0; i < eventCount; i++) {
    const kind = rand()
    if (kind < 0.12) pieces.push(': comment ' + i + '\n')
    if (kind > 0.9) pieces.push('\n')
    if (rand() < 0.7) pieces.push('id: ' + (i + 1) + '\n')
    if (rand() < 0.8) pieces.push('event:' + (rand() < 0.5 ? ' ' : '') + types[Math.floor(rand() * types.length)] + '\n')
    const dataLines = Math.floor(rand() * 4)
    for (let d = 0; d < dataLines; d++) {
      pieces.push('data:' + (rand() < 0.5 ? ' ' : '') + JSON.stringify({ n: i, d, pad: 'é'.repeat(Math.floor(rand() * 5)) }) + '\n')
    }
    if (rand() < 0.1) pieces.push('retry: 3000\n')
    pieces.push('\n')
  }
  return pieces.join('')
}

// The terminator of a line may be LF, CRLF or a lone CR (WHATWG HTML, "Server-sent events"). The
// events of a stream do not depend on which one a server picks, so every variant of the same
// stream must give the events of its LF form.
const LINE_ENDS = { LF: '\n', CRLF: '\r\n', CR: '\r' }

function withLineEnd(stream, end) {
  return stream.replace(/\n/g, end)
}

function withMixedLineEnds(stream, rand) {
  const ends = Object.values(LINE_ENDS)
  let mixed = ''
  let previous = ''
  for (const char of stream) {
    if (char !== '\n') {
      mixed += char
      previous = ''
      continue
    }
    // A lone CR with an LF right behind it is one CRLF, not two line ends: never build that pair.
    const allowed = previous === '\r' ? ends.filter(end => end !== '\n') : ends
    previous = allowed[Math.floor(rand() * allowed.length)]
    mixed += previous
  }
  return mixed
}

function parseChunks(chunks) {
  const events = []
  const parser = new SseParser(ev => events.push(ev))
  for (const chunk of chunks) parser.push(chunk)
  return events
}

suite('SSE parser', function () {
  test('parses id / event / multi-line data and ignores comments', () => {
    const events = parseWith(
      ': hello\n\nid: 7\nevent: task_changed\ndata: {"a":1}\ndata: second\n\n: ping\n\nevent: heartbeat\n\n',
      [1000]
    )
    assert.deepStrictEqual(events, [
      { id: '7', type: 'task_changed', data: '{"a":1}\nsecond' },
      { id: null, type: 'heartbeat', data: '' }
    ])
  })

  test('is invariant to chunk boundaries and matches the legacy split-based parser', () => {
    const rand = mulberry32(20261019)
    for (let round = 0; round < 60; round++) {
      const stream = randomStream(rand, 40)
      const whole = legacyParse(stream, [stream.length + 1])
      for (const sizes of [[1], [2], [3, 5, 7], [64], [stream.length + 1]]) {
        assert.deepStrictEqual(parseWith(stream, sizes), whole, `round ${round} sizes ${sizes}`)
        assert.deepStrictEqual(legacyParse(stream, sizes), whole, `legacy round ${round} sizes ${sizes}`)
      }
    }
  })

  test('a line of exactly the limit is accepted, one char more overflows', () => {
    const max = 1000
    const okLine = 'data: ' + 'x'.repeat(max - 6)
    assert.strictEqual(okLine.length, max)
    const events = parseWith(okLine + '\n\n', [97], max)
    assert.strictEqual(events.length, 1)

    const parser = new SseParser(() => {}, max)
    assert.throws(
      () => {
        parser.push('data: ' + 'x'.repeat(max - 5))
        parser.push('\n')
      },
      err => err instanceof SseBufferOverflowError && err.limit === max
    )
  })

  test('an unterminated line overflows as soon as it passes the limit', () => {
    const max = 4096
    const parser = new SseParser(() => {}, max)
    let pushed = 0
    assert.throws(() => {
      for (;;) {
        parser.push('z'.repeat(512))
        pushed += 512
        assert.ok(pushed <= max + 512, 'parser kept buffering past the limit')
      }
    }, SseBufferOverflowError)
    assert.ok(pushed >= max - 512)
  })

  test('a complete over-long line inside a single chunk overflows too', () => {
    const parser = new SseParser(() => {}, 100)
    assert.throws(() => parser.push('data: ' + 'y'.repeat(500) + '\n'), SseBufferOverflowError)
  })

  test('many small data lines of one event are bounded as a whole', () => {
    const max = 1000
    const parser = new SseParser(() => {}, max)
    assert.throws(() => {
      for (let i = 0; i < 1000; i++) parser.push('data: ' + 'q'.repeat(50) + '\n')
    }, SseBufferOverflowError)
  })

  test('state is released after every event (no accumulation across events)', () => {
    const max = 1000
    const events = []
    const parser = new SseParser(ev => events.push(ev), max)
    for (let i = 0; i < 500; i++) parser.push('data: ' + 'k'.repeat(400) + '\n\n')
    assert.strictEqual(events.length, 500)
  })

  test('default limit stays at 1 MiB', () => {
    assert.strictEqual(SSE_MAX_BUFFER_CHARS, 1024 * 1024)
  })

  test('hostile 64 MiB line is rejected in linear time without buffering it', () => {
    const parser = new SseParser(() => {})
    const chunk = 'z'.repeat(64 * 1024)
    const started = process.hrtime.bigint()
    let pushedChunks = 0
    assert.throws(() => {
      parser.push('data: ')
      for (let i = 0; i < 1024; i++) {
        parser.push(chunk)
        pushedChunks += 1
      }
    }, SseBufferOverflowError)
    const elapsedMs = Number(process.hrtime.bigint() - started) / 1e6
    assert.ok(pushedChunks <= SSE_MAX_BUFFER_CHARS / chunk.length + 1, `accepted ${pushedChunks} chunks`)
    assert.ok(elapsedMs < 500, `took ${elapsedMs.toFixed(1)} ms`)
  })

  test('a long unterminated line built from tiny chunks costs linear time', () => {
    const events = []
    const parser = new SseParser(ev => events.push(ev))
    const started = process.hrtime.bigint()
    parser.push('data: ')
    for (let i = 0; i < 900000; i++) parser.push('a')
    parser.push('\n\n')
    const elapsedMs = Number(process.hrtime.bigint() - started) / 1e6
    assert.strictEqual(events.length, 1)
    assert.strictEqual(events[0].data.length, 900000)
    assert.ok(elapsedMs < 1000, `took ${elapsedMs.toFixed(1)} ms`)
  })

  test('a long well-formed stream of small events parses in linear time', () => {
    const events = []
    const parser = new SseParser(ev => events.push(ev))
    const frame = 'id: 1\nevent: task_changed\ndata: {"task_id":"t","new_status":"active"}\n\n'
    const chunk = frame.repeat(500)
    const started = process.hrtime.bigint()
    for (let i = 0; i < 200; i++) parser.push(chunk)
    const elapsedMs = Number(process.hrtime.bigint() - started) / 1e6
    assert.strictEqual(events.length, 100000)
    assert.ok(elapsedMs < 3000, `took ${elapsedMs.toFixed(1)} ms`)
  })
  const FRAMED = 'id: 42\nevent: task_changed\ndata: {"a":1}\n\n: ping\n\nevent: heartbeat\n\n'
  const FRAMED_EVENTS = [
    { id: '42', type: 'task_changed', data: '{"a":1}' },
    { id: null, type: 'heartbeat', data: '' }
  ]

  for (const [name, end] of Object.entries(LINE_ENDS)) {
    test(`${name} line ends: the stream gives the same events at every split and one char at a time`, () => {
      const stream = withLineEnd(FRAMED, end)
      assert.deepStrictEqual(parseChunks([stream]), FRAMED_EVENTS)
      for (let cut = 0; cut <= stream.length; cut++) {
        assert.deepStrictEqual(parseChunks([stream.slice(0, cut), stream.slice(cut)]), FRAMED_EVENTS, `cut at ${cut}`)
      }
      assert.deepStrictEqual(parseChunks(stream.split('')), FRAMED_EVENTS)
    })
  }

  test('a CRLF cut between its CR and its LF is one line end, not an empty line', () => {
    // Read as two line ends, the LF would be an empty line: the event would be sent after
    // "data: a" and "data: b" would open a second one.
    const events = parseChunks(['data: a\r', '\ndata: b\r\n\r\n'])
    assert.deepStrictEqual(events, [{ id: null, type: null, data: 'a\nb' }])
  })

  test('an empty chunk between the CR and the LF of one CRLF changes nothing', () => {
    assert.deepStrictEqual(parseChunks(['data: a\r', '', '\ndata: b\r\n\r\n']), [
      { id: null, type: null, data: 'a\nb' }
    ])
  })

  test('a CR at the end of a chunk ends its line when no LF follows', () => {
    assert.deepStrictEqual(parseChunks(['data: a\r', 'data: b\r\r']), [{ id: null, type: null, data: 'a\nb' }])
  })

  test('an LF at the start of a chunk is an empty line unless a CR just before it ended the line', () => {
    // After "data: a\n" the next LF is a real empty line: the event must be sent.
    assert.deepStrictEqual(parseChunks(['data: a\n', '\n']), [{ id: null, type: null, data: 'a' }])
    // The second CR of "\r\r" is an empty line; the LF that opens the next chunk is the second
    // half of its CRLF, so it is not one more empty line.
    assert.deepStrictEqual(parseChunks(['data: a\r\r', '\n', 'data: b\n\n']), [
      { id: null, type: null, data: 'a' },
      { id: null, type: null, data: 'b' }
    ])
  })

  test('the pending CR of an earlier chunk is forgotten once the next chunk has text', () => {
    // If the "skip one LF" memory outlived the chunk after it, the empty line below would be
    // swallowed and the first event would never be sent.
    assert.deepStrictEqual(parseChunks(['data: a\r', 'data: b\n', '\n']), [{ id: null, type: null, data: 'a\nb' }])
  })

  test('line ends may be mixed inside one stream', () => {
    assert.deepStrictEqual(parseChunks(['id: 1\r\nevent: x\rdata: y\n\r\nid: 2\ndata: z\r\n\n']), [
      { id: '1', type: 'x', data: 'y' },
      { id: '2', type: null, data: 'z' }
    ])
  })

  test('a byte order mark in front of the stream is not part of the first field name', () => {
    const stream = 'id: 1\nevent: task_changed\ndata: x\n\n'
    const expected = [{ id: '1', type: 'task_changed', data: 'x' }]
    assert.deepStrictEqual(parseChunks(['\uFEFF' + stream]), expected)
    assert.deepStrictEqual(parseChunks(['\uFEFF', stream]), expected)
    assert.deepStrictEqual(parseChunks(['', '\uFEFF', '', stream]), expected)
    assert.deepStrictEqual(parseChunks(('\uFEFF' + stream).split('')), expected)
  })

  test('only one byte order mark, the one in front of the stream, is dropped', () => {
    // A mark inside the stream belongs to a field name: that line names no field and is ignored.
    assert.deepStrictEqual(parseChunks(['data: a\n\n', '\uFEFFdata: b\n\n']), [{ id: null, type: null, data: 'a' }])
    assert.deepStrictEqual(parseChunks(['\uFEFF\uFEFFdata: a\n\n']), [])
    assert.deepStrictEqual(parseChunks(['data: a\n\n\uFEFFdata: b\n\n']), [{ id: null, type: null, data: 'a' }])
  })

  test('random streams with random line ends give the events of their LF form, at any chunk size', () => {
    const rand = mulberry32(20261116)
    for (let round = 0; round < 60; round++) {
      const stream = randomStream(rand, 40)
      const expected = legacyParse(stream, [stream.length + 1])
      for (const sizes of [[1], [2], [3, 5, 7], [64], [stream.length + 1]]) {
        for (const [name, end] of Object.entries(LINE_ENDS)) {
          assert.deepStrictEqual(parseWith(withLineEnd(stream, end), sizes), expected, `${name} round ${round} sizes ${sizes}`)
        }
        const mixed = withMixedLineEnds(stream, rand)
        assert.deepStrictEqual(parseWith(mixed, sizes), expected, `mixed round ${round} sizes ${sizes}`)
        assert.deepStrictEqual(parseWith('\uFEFF' + mixed, sizes), expected, `BOM mixed round ${round} sizes ${sizes}`)
      }
    }
  })

  for (const [name, end] of Object.entries(LINE_ENDS)) {
    test(`${name} line ends: a line of exactly the limit is accepted, one char more overflows`, () => {
      const max = 1000
      const okLine = 'data: ' + 'x'.repeat(max - 6)
      assert.strictEqual(okLine.length, max)
      assert.strictEqual(parseWith(okLine + end + end, [97], max).length, 1)
      // The line end may come in a later chunk than the last char of the line.
      const events = []
      const parser = new SseParser(ev => events.push(ev), max)
      parser.push(okLine)
      parser.push(end + end)
      assert.strictEqual(events.length, 1)
      const tooLong = new SseParser(() => {}, max)
      assert.throws(
        () => {
          tooLong.push(okLine + 'x')
          tooLong.push(end)
        },
        err => err instanceof SseBufferOverflowError && err.limit === max
      )
    })
  }

  test('a long CRLF stream of small events parses in linear time', () => {
    const events = []
    const parser = new SseParser(ev => events.push(ev))
    const frame = 'id: 1\r\nevent: task_changed\r\ndata: {"task_id":"t","new_status":"active"}\r\n\r\n'
    const chunk = frame.repeat(500)
    const started = process.hrtime.bigint()
    for (let i = 0; i < 100; i++) parser.push(chunk)
    const elapsedMs = Number(process.hrtime.bigint() - started) / 1e6
    assert.strictEqual(events.length, 50000)
    assert.ok(elapsedMs < 3000, `took ${elapsedMs.toFixed(1)} ms`)
  })
})
