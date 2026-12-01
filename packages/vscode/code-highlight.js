;(function () {
  if (typeof Prism === 'undefined' || !Prism || !Prism.hooks) return

  const MAX_CODE_CHARS = 12000

  // A component holds the grammar of one language. `aliases` are the other names of that language. Prism
  // registers some of them itself, and the script registers the rest once the component has loaded.
  const COMPONENTS = {
    bash: { aliases: ['sh', 'shell', 'zsh'] },
    c: {},
    cpp: { requires: ['c'] },
    csharp: { aliases: ['cs', 'dotnet'] },
    diff: { aliases: ['patch'] },
    docker: { aliases: ['dockerfile'] },
    go: { aliases: ['golang'] },
    ini: {},
    java: {},
    json: { aliases: ['webmanifest', 'jsonc'] },
    jsx: {},
    kotlin: { aliases: ['kt', 'kts'] },
    lua: {},
    makefile: { aliases: ['make'] },
    markdown: { aliases: ['md'] },
    'markup-templating': {},
    nginx: {},
    php: { requires: ['markup-templating'] },
    powershell: { aliases: ['pwsh', 'ps1'] },
    python: { aliases: ['py'] },
    ruby: { aliases: ['rb'] },
    rust: { aliases: ['rs'] },
    scss: {},
    'shell-session': { requires: ['bash'], aliases: ['shellsession', 'sh-session', 'console'] },
    sql: {},
    swift: {},
    toml: {},
    tsx: { requires: ['jsx', 'typescript'] },
    typescript: { aliases: ['ts'] },
    yaml: { aliases: ['yml'] }
  }

  const script = typeof document === 'undefined' ? null : document.currentScript
  const data = (script && script.dataset) || {}
  const version = data.version || ''
  const nonce = (script && script.nonce) || ''
  const base = (data.componentsUrl || '/static/js/prism-components').replace(/\/+$/, '') + '/'

  const componentOf = new Map()
  Object.keys(COMPONENTS).forEach(name => {
    componentOf.set(name, name)
    ;(COMPONENTS[name].aliases || []).forEach(alias => componentOf.set(alias, name))
  })

  const loads = new Map()

  function addScript(name) {
    return new Promise(resolve => {
      const element = document.createElement('script')
      element.async = true
      element.src = base + 'prism-' + name + '.min.js' + (version ? '?v=' + encodeURIComponent(version) : '')
      if (nonce) element.nonce = nonce
      element.onload = () => {
        element.remove()
        resolve(true)
      }
      element.onerror = () => {
        element.remove()
        resolve(false)
      }
      document.head.appendChild(element)
    })
  }

  function shareGrammar(name) {
    ;(COMPONENTS[name].aliases || []).forEach(alias => {
      Prism.languages[alias] = Prism.languages[name]
    })
  }

  function load(name) {
    let pending = loads.get(name)
    if (!pending) {
      pending = Promise.all((COMPONENTS[name].requires || []).map(load))
        .then(loaded => (loaded.every(Boolean) ? addScript(name) : false))
        .then(loaded => {
          const ready = loaded && Boolean(Prism.languages[name])
          if (ready) shareGrammar(name)
          return ready
        })
        .catch(() => false)
      loads.set(name, pending)
    }
    return pending
  }

  Prism.hooks.add('before-highlight', env => {
    if (env.code.length > MAX_CODE_CHARS) env.grammar = null
  })

  Prism.hooks.add('complete', env => {
    const name = componentOf.get(env.language)
    if (!name || env.grammar || !env.code || env.code.length > MAX_CODE_CHARS) return
    load(name)
      .then(loaded => {
        if (loaded && Prism.languages[env.language] && env.element.isConnected !== false) {
          Prism.highlightElement(env.element)
        }
      })
      .catch(error => console.debug('code highlight failed:', error))
  })

  Prism.plugins.aiiaCodeHighlight = { maxChars: MAX_CODE_CHARS }
})()
