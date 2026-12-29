// Two pretend computers that behave like the Rust engine, so the panel can be
// tried in a browser. None of this goes into the app.
{
  const $ = s => document.querySelector(s)
  const NAMES = { mac: 'MacBook-Air.local', windows: 'DESKTOP-7Q2K' }
  const other = os => (os === 'mac' ? 'windows' : 'mac')
  const short = name => name.replace(/\.local$/, '')
  const newNumber = () => String(crypto.getRandomValues(new Uint32Array(1))[0] % 1e6).padStart(6, '0').replace(/(...)/, '$1 ')

  // ---- The pretend engine

  let theme = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
  let hands = null // which computer's keyboard is on the other one
  let link, hosts, timers = []
  const later = (ms, f) => timers.push(setTimeout(f, ms))

  const SITUATIONS = {
    'first-launch': ['First launch', () => { link = 'nearby'; discover() }],
    approve: ['Approve', () => { link = 'nearby'; see(); ask('windows') }],
    connected: ['Connected', () => {}],
    'mac-controls': ['Mac controls PC', () => { hands = 'mac' }],
    'pc-controls': ['PC controls Mac', () => { hands = 'windows' }],
    looking: ['Looking', () => { link = 'waiting' }],
    problem: ['Can’t connect', () => { link = 'waiting'; hosts.mac.problem = hosts.windows.problem = 'The two computers run different versions. Update both.' }],
    permission: ['Mac permission', () => { hosts.mac.capturing = false; link = 'waiting' }],
    listen: ['Input Monitoring off', () => { hosts.mac.capturing = false; hosts.mac.missing = 'Input Monitoring' }],
  }

  function reset() {
    timers.forEach(clearTimeout)
    timers = []
    hands = null
    link = 'connected'
    const fresh = () => ({ capturing: true, swap: true, pointer: 1, scroll: 1, login: false, problem: '', error: '', fresh: false, link: null, number: '', nearby: [], version: '0.1.1', update: { step: 'idle' } })
    hosts = { mac: fresh(), windows: fresh() }
  }

  function see() {
    for (const os of ['mac', 'windows']) hosts[os].nearby = [{ id: other(os), name: NAMES[other(os)], os: other(os) }]
  }

  const discover = () => later(1600, () => { see(); render() })

  function ask(os) {
    const number = newNumber()
    Object.assign(hosts[os], { link: 'confirm', asking: true, number, error: '' })
    Object.assign(hosts[other(os)], { link: 'asked', asking: false, number, error: '' })
    open(other(os), true) // a request must not wait unseen
  }

  function situation(name) {
    reset()
    SITUATIONS[name][1]()
    // Start the panels over, so each situation opens the way a launch would.
    for (const os of ['mac', 'windows']) mount(os)
    document.querySelectorAll('#situations button').forEach(b => b.setAttribute('aria-pressed', b.dataset.v === name))
    render()
  }

  function act(os, action, value) {
    const h = hosts[os], o = hosts[other(os)]
    if (action === 'switch' && link === 'connected' && !h.link) {
      hands = hands === os ? null : os // the latest switch wins
      hosts.mac.fresh = hosts.windows.fresh = false
      render()
      announce(os)
      return
    }
    if (action === 'set') Object.assign(h, value)
    if (action === 'permission') later(500, () => { h.capturing = true; render(); comeUp() })
    if (action === 'connect') { hands = null; ask(os) }
    if (action === 'connect-address') {
      if ([NAMES[other(os)], short(NAMES[other(os)])].some(n => n.toLowerCase() === value.toLowerCase())) { hands = null; ask(os) }
      else h.error = `Nothing answered at “${value}”.`
    }
    if (action === 'cancel') h.link = o.link = null
    if (action === 'refuse') {
      h.link = o.link = null
      o.error = `${short(NAMES[os])} didn’t allow it.`
    }
    if (action === 'allow') {
      h.link = 'asking'
      if (o.link === 'asking') {
        h.link = o.link = null
        h.fresh = o.fresh = true
        link = 'connected'
      }
    }
    if (action === 'forget') { hands = null; link = 'nearby'; see() }
    if (action === 'quit' || action === 'close') open(os, false)
    if (action === 'update') update(os)
    if (action === 'settings-file' || action === 'log') say(os, os, action === 'log' ? 'The app would open abra.log now' : 'The app would open config.toml now')
    if (action === 'privacy') say(os, os, 'The app would open PRIVACY.md in the browser now')
    render()
  }

  // On a Mac the app installs it. On Windows it opens the download page.
  function update(os) {
    const h = hosts[os]
    const then = (ms, step, more) => later(ms, () => { h.update = { step, ...more }; render() })
    if (h.update.step === 'found' && os === 'windows') say(os, os, 'The app would open the download page now')
    else if (h.update.step === 'found') {
      h.update = { step: 'getting' }
      then(2600, 'done')
      later(3800, () => { h.version = '0.1.2'; h.update = { step: 'idle' }; render() })
    } else {
      h.update = { step: 'looking' }
      if (h.version === '0.1.2') then(1200, 'none')
      else then(1200, 'found', { version: '0.1.2', installs: os === 'mac' })
    }
  }

  const comeUp = () => link === 'waiting' && later(1100, () => { link = 'connected'; render() })

  // ---- The pretend desktops

  // The same shapes as crates/app/src/icon.rs.
  const mark = (left, right) => `<path fill="${left}" d="M4.14 -34.06L-2.66 -1.88A3 3 0 0 1 -2.93 -1.12L-20.25 32.39A7.6 7.6 0 0 1 -33.69 25.29L-.69 -35.84A2.6 2.6 0 0 1 4.14 -34.06Z"/><path fill="${right}" d="M11.16-36.5H13.8L22 .7H3.25ZM3.2 3.3H23L36 36.5H22Z"/>`
  const plain = (left, right) => `<svg viewBox="-40 -40 80 80">${mark(left, right)}</svg>`
  const badge = (tile, left, right) => `<svg viewBox="-50 -50 100 100"><rect x="-50" y="-50" width="100" height="100" rx="24" fill="${tile}"/><g transform="scale(.86)">${mark(left, right)}</g></svg>`
  // While you are on the other computer, the icon is a tile in that one's color.
  const LOOKS = {
    mac: { off: plain('currentColor', 'currentColor'), ready: plain('currentColor', 'currentColor'), away: badge('#1c86f5', '#fff', '#fff') },
    // Windows does not recolor tray icons, so these must show up on any taskbar.
    windows: { off: plain('#8e8e99', '#8e8e99'), ready: plain('#8e93a3', '#1c86f5'), away: badge('#6b7080', '#fff', '#fff') },
  }
  const panels = {}

  function mount(os) {
    const root = document.createElement('div')
    $(`#${os} .holder`).replaceChildren(root)
    panels[os] = mountPanel(root, (action, value) => act(os, action, value))
  }

  function render() {
    document.documentElement.classList.toggle('dark', theme === 'dark')
    for (const os of ['mac', 'windows']) {
      const { link: own, ...h } = hosts[os]
      const up = link === 'connected' && !own
      panels[os].update({
        ...h, os, theme, me: NAMES[os], known: link === 'nearby' ? '' : NAMES[other(os)], peer: link === 'nearby' && !own ? '' : NAMES[other(os)], link: own || link, hotkey: 'ctrl+alt+space', dials: os === 'windows', address: '192.168.1.20',
        controlling: up && hands === os, controlled: up && hands === other(os),
      })
      const look = up && hands === os ? 'away' : up && h.capturing ? 'ready' : 'off'
      $(`#${os} .icon`).dataset.look = look
      $(`#${os} .icon`).innerHTML = LOOKS[os][look]
    }
    document.querySelectorAll('#themes button').forEach(b => b.setAttribute('aria-pressed', b.dataset.v === theme))
  }

  function open(os, yes) {
    $(`#${os} .holder`).classList.toggle('closed', !yes)
    $(`#${os} .icon`).setAttribute('aria-expanded', yes)
  }

  // With the panel closed, a switch must still be impossible to miss.
  function announce(by) {
    for (const os of ['mac', 'windows']) {
      if (!$(`#${os} .holder`).classList.contains('closed')) continue
      const mine = os === by, on = hands === by, them = short(NAMES[other(os)]), here = os === 'mac' ? 'this Mac' : 'this PC'
      say(os, mine && !on ? os : other(os), mine ? (on ? `Controlling ${them}` : `Back on ${here}`) : on ? `${them} is controlling ${here}` : `${them} left`)
    }
  }
  const noteTimers = {}
  function say(os, about, words) {
    const note = $(`#${os} .note`)
    note.dataset.os = about
    note.innerHTML = `${pointer(about)}<span></span>`
    note.querySelector('span').textContent = words
    note.classList.add('on')
    clearTimeout(noteTimers[os])
    noteTimers[os] = setTimeout(() => note.classList.remove('on'), 1500)
  }

  // ---- The page around them

  const clock = () => document.querySelectorAll('time').forEach(t => (t.textContent = new Date().toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })))
  clock()
  setInterval(clock, 5000)

  let active = 'mac' // whose keyboard you are "typing on": the one last touched
  for (const os of ['mac', 'windows']) {
    const icon = $(`#${os} .icon`)
    icon.onclick = () => open(os, $(`#${os} .holder`).classList.contains('closed'))
    $(`#${os}`).addEventListener('pointerdown', e => {
      active = os
      if (!e.target.closest('.holder, .icon')) open(os, false)
    })
    open(os, true)
  }
  addEventListener('keydown', e => {
    if (e.code === 'Space' && e.ctrlKey && e.altKey) {
      e.preventDefault()
      if (!e.repeat) act(active, 'switch')
    }
  })

  const show = v => {
    $('main').dataset.show = v
    document.querySelectorAll('#screens button').forEach(b => b.setAttribute('aria-pressed', b.dataset.v === v))
    if (v !== 'both') active = v
  }
  document.querySelectorAll('#screens button').forEach(b => (b.onclick = () => show(b.dataset.v)))
  document.querySelectorAll('#themes button').forEach(b => (b.onclick = () => { theme = b.dataset.v; render() }))
  show('both')

  $('#situations').innerHTML = Object.entries(SITUATIONS).map(([v, [text]]) => `<button type="button" data-v="${v}">${text}</button>`).join('')
  const start = name => { for (const os of ['mac', 'windows']) open(os, true); situation(name) }
  const fromHash = () => (location.hash.slice(1) in SITUATIONS ? location.hash.slice(1) : 'first-launch')
  $('#situations').onclick = e => {
    const name = e.target.dataset.v
    if (!name) return
    history.replaceState(null, '', `#${name}`) // survives a refresh
    start(name)
  }
  addEventListener('hashchange', () => start(fromHash()))

  start(fromHash())
}
