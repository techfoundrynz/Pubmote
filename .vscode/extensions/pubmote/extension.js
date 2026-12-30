// The buttons of the sidebar and the status bar. firmware/tools/remote.py does the work.
const { execFile, spawn } = require('node:child_process');
const path = require('node:path');
const { createInterface } = require('node:readline');
const vscode = require('vscode');

const ROOT = path.resolve(__dirname, '../../..');
const SCRIPT = path.join(ROOT, 'firmware/tools/remote.py');
const AUTO = 'Auto';
const PYTHON = process.platform === 'win32' ? 'python' : 'python3';
const { window, commands, tasks } = vscode;

/** What `remote.py info` tells: board, boards, ports, clears, tools. */
let state = { board: null, boards: {}, ports: [], clears: {}, tools: [] };
/** The port that the user chose, for as long as it is there. */
let chosenPort;
let toolsChecked = false;
/** Whether an action asks or works. */
let active = false;
/** The name of the task that builds or writes. */
let busy;
const changed = new vscode.EventEmitter();
const wait = (time) => new Promise((resolve) => setTimeout(resolve, time));

/** Runs a script in the background. Resolves to what it prints. */
function python(args) {
  return new Promise((resolve, reject) =>
    execFile(PYTHON, args, { cwd: ROOT, windowsHide: true }, (error, stdout, stderr) => {
      if (!error) return resolve(stdout);
      return reject(
        new Error(
          error.code === 'ENOENT'
            ? 'Python 3.11 or later is missing.'
            : stderr.trim() || error.message,
        ),
      );
    }),
  );
}

async function refresh(...options) {
  return show(await python([SCRIPT, 'info', ...options]));
}

/** Takes over the new state. */
function show(json) {
  const now = (state = JSON.parse(json));
  if (!state.ports.some((port) => port.device === chosenPort)) chosenPort = undefined;
  changed.fire();
  return now;
}

/** Follows what is plugged in. Ends with VS Code, because its stdin closes. */
function watch() {
  const child = spawn(PYTHON, [SCRIPT, 'watch'], { cwd: ROOT, windowsHide: true });
  child.on('error', () => {}); // `refresh` shows why.
  createInterface(child.stdout).on('line', show);
  return { dispose: () => child.kill() };
}

/** Our task with this name, if it runs. */
function running(name) {
  return tasks.taskExecutions.find(
    ({ task }) => task.source === 'Pubmote' && task.name === name,
  );
}

/** Ends a task. One that still runs does not start again. */
async function stop(name) {
  const execution = running(name);
  if (!execution) return;
  await new Promise((resolve) => {
    const listener = tasks.onDidEndTask((event) => {
      if (event.execution !== execution) return;
      listener.dispose();
      resolve();
    });
    execution.terminate();
  });
}

/** Runs remote.py in a terminal. Resolves to its exit code, or undefined if the user closed it. */
async function run(name, args, focus = false, background = false) {
  const task = new vscode.Task(
    { type: 'pubmote', command: args.join(' ') },
    vscode.workspace.getWorkspaceFolder(vscode.Uri.file(ROOT)) ?? vscode.TaskScope.Workspace,
    name,
    'Pubmote',
    new vscode.ProcessExecution(PYTHON, [SCRIPT, ...args], { cwd: ROOT }),
    background ? '$pubmote-rustc-simulator' : '$pubmote-rustc',
  );
  // Then a build that worked clears the Problems panel, although the task goes on.
  task.isBackground = background;
  task.presentationOptions = {
    focus,
    clear: true,
    panel: vscode.TaskPanelKind.Dedicated,
    showReuseMessage: false,
  };
  let execution;
  const ended = new Promise((resolve) => {
    const listeners = [
      tasks.onDidEndTaskProcess((event) => event.execution === execution && done(event.exitCode)),
      // Also if the process never started.
      tasks.onDidEndTask((event) => event.execution === execution && setTimeout(done, 500)),
    ];
    const done = (code) => {
      listeners.forEach((listener) => listener.dispose());
      resolve(code);
    };
  });
  execution = await tasks.executeTask(task);
  return ended;
}

/** Returns whether it worked. False if the user ended it. */
function check(name, code) {
  // 130: ended with Ctrl+C.
  if (code && code !== 130)
    throw Object.assign(new Error(`${name} failed. The terminal shows why.`), { again: true });
  return code === 0;
}

/** Like `run`, and shows that it is busy. Returns whether it worked. False if the user ended it. */
async function work(name, args) {
  busy = name;
  changed.fire();
  let code;
  try {
    code = await run(name, args);
  } finally {
    await refresh().catch(() => {});
    busy = undefined;
    changed.fire();
  }
  return check(name, code);
}

async function chooseBoard() {
  await refresh();
  const items = Object.entries(state.boards).map(([label, detail]) => ({
    label,
    detail,
    description: label === state.board ? 'current' : '',
  }));
  const item = await window.showQuickPick(items, {
    title: 'Which remote do you have?',
    matchOnDetail: true,
  });
  if (item) await refresh('--board', item.label);
  return Boolean(item);
}

async function choosePort(auto = false) {
  await refresh();
  if (!state.ports.length) {
    const title =
      'Waiting for the remote. Connect USB, or hold its power button for a second if it sleeps.';
    await window.withProgress(
      { location: vscode.ProgressLocation.Notification, title, cancellable: true },
      async (_, token) => {
        while (!state.ports.length && !token.isCancellationRequested) {
          await wait(200);
        }
      },
    );
    // The message takes the focus when it closes, and the list would close with it.
    await wait(500);
  }
  if (!state.ports.length) return undefined;
  const items = state.ports.map((port) => ({
    label: port.device,
    description: port.known ? 'flashed before' : '',
    detail: port.description,
  }));
  if (auto) items.unshift({ label: AUTO, detail: 'The remote that you flashed before' });
  const item = await window.showQuickPick(items, {
    title: `Which one is the remote (${state.board})?`,
    placeHolder: 'A VESC Express can look the same: if in doubt, unplug it.',
    ignoreFocusOut: true,
  });
  if (item) chosenPort = item.label === AUTO ? undefined : item.label;
  changed.fire();
  return item?.label;
}

/** The chosen port, or the only one where this board was flashed before. */
function knownPort() {
  const known = state.ports.filter((port) => port.known);
  return chosenPort ?? (known.length === 1 ? known[0].device : undefined);
}

function portText() {
  return knownPort() ?? (state.ports.length ? 'Choose port' : 'No remote');
}

/** Returns whether the tools are there. */
async function checkTools(always = false) {
  if (toolsChecked && !always) return true;
  const { tools } = await window.withProgress(
    { location: vscode.ProgressLocation.Window, title: 'Checking the tools' },
    () => refresh('--tools'),
  );
  if (!tools.length) {
    toolsChecked = true;
    if (always) window.showInformationMessage('All tools are there.');
    return true;
  }
  const page = tools.find((tool) => tool.page)?.page;
  const install = tools.some((tool) => !tool.page) && 'Install';
  const goOn = !always && !tools.some((tool) => tool.missing) && 'Continue Anyway';
  const answer = await window.showWarningMessage(
    'Some tools for the firmware are not ready',
    { modal: true, detail: tools.map((tool) => tool.problem).join('\n') },
    ...[install, page && 'Open Download Page', goOn].filter(Boolean),
  );
  if (answer === 'Open Download Page') await vscode.env.openExternal(vscode.Uri.parse(page));
  if (answer && answer === install) toolsChecked = await work('Check tools', ['tools', '--yes']);
  if (answer && answer === goOn) toolsChecked = true;
  return toolsChecked;
}

/** Asks for what is missing, then builds or writes. Returns the port, or true for a build. */
async function start(name, command) {
  await refresh();
  if (!(await checkTools()) || (!state.board && !(await chooseBoard()))) return undefined;
  if (command === 'build') return work(name, ['build']);
  const port = knownPort() ?? (await choosePort());
  if (!port) return undefined;
  if (state.clears[command]) {
    const detail = `${state.clears[command]}\n\n${state.board} on ${port}`;
    if (!(await window.showWarningMessage(`${name}?`, { modal: true, detail }, name)))
      return undefined;
  }
  return (await work(name, [command, '--port', port, '--yes'])) ? port : undefined;
}

async function monitor(port) {
  if (!port) {
    await refresh();
    if (!state.board && !(await chooseBoard())) return undefined;
    port = knownPort() ?? (await choosePort());
    if (!port) return undefined;
  }
  await stop('Monitor');
  // Not awaited: it runs until the user ends it.
  run('Monitor', ['monitor', '--port', port], true);
}

async function simulator() {
  await refresh();
  if (!state.board && !(await chooseBoard())) return;
  await stop('Simulator');
  // Not awaited: it runs until the user closes its window.
  run('Simulator', ['simulator'], false, true)
    .then((code) => check('Simulator', code))
    .catch((error) => showError(error, 'simulator'));
}

const ACTIONS = {
  build: () => start('Build', 'build'),
  flash: () => start('Flash', 'flash'),
  flashMonitor: async () => {
    const port = await start('Flash', 'flash');
    if (port) await monitor(port);
  },
  monitor: () => monitor(),
  simulator,
  fs: () => start('Write file system', 'fs'),
  erase: () => start('Erase everything and flash', 'erase'),
  clean: () => work('Clean', ['clean']),
  tools: () => checkTools(true),
  board: chooseBoard,
  port: async () => (state.board || (await chooseBoard())) && choosePort(true),
  refresh: () => refresh(),
};

/** Not awaited: the message can stay open for long. */
function showError(error, name) {
  window
    .showErrorMessage(`Pubmote: ${error.message}`, ...(error.again ? ['Try Again'] : []))
    .then((answer) => answer && perform(name));
}

/** Runs one action at a time. */
async function perform(name) {
  if (active) {
    if (busy) window.showInformationMessage(`${busy} is still running.`);
    return;
  }
  active = true;
  try {
    await ACTIONS[name]();
  } catch (error) {
    showError(error, name);
  } finally {
    active = false;
  }
}

/** Command, label, icon, tooltip. */
const ROWS = [
  ['build', 'Build', 'check', 'Compile errors show in the Problems panel'],
  ['flash', 'Flash', 'arrow-right', 'Builds first. Settings, pairings, Wi-Fi and games stay'],
  ['flashMonitor', 'Flash and monitor', 'rocket', 'The same, then shows the log'],
  ['monitor', 'Monitor', 'terminal', 'Shows the log and takes commands'],
  [
    'simulator',
    'Simulator',
    'play',
    'Builds the firmware for this computer and opens it in a window, with the games of fs/games. Click again to restart',
  ],
  [
    'fs',
    'Write file system',
    'folder',
    'Writes the games of fs/games. Settings, pairings and high scores stay',
  ],
  ['erase', 'Erase everything and flash', 'flame', 'Starts from zero'],
  ['clean', 'Clean', 'trash', 'Deletes what Cargo compiled. The next build takes much longer'],
  ['tools', 'Check tools', 'tools', 'Finds missing tools and installs them'],
];

function row([command, label, icon, tooltip], description) {
  const item = new vscode.TreeItem(label);
  Object.assign(item, {
    tooltip,
    description,
    iconPath: new vscode.ThemeIcon(icon),
    command: { command: `pubmote.${command}`, title: label },
  });
  return item;
}

function rows() {
  return [
    row(
      ['board', 'Board', 'circuit-board', state.boards[state.board]],
      state.board ?? 'Choose board',
    ),
    row(['port', 'Port', 'plug', 'Choose the port of the remote'], portText()),
    ...ROWS.map((action) => {
      if (action[1] === busy) return row([action[0], action[1], 'sync~spin', action[3]], 'running');
      if (action[0] !== 'simulator' || !running('Simulator')) return row(action);
      return Object.assign(row(action, 'running'), { contextValue: 'simulatorRuns' });
    }),
  ];
}

/** Gives the Slint extension the language server of our fork. */
async function syncSlint() {
  if (!vscode.extensions.getExtension('slint.slint')) return;
  const server = () => vscode.workspace.getConfiguration('slint').get('lspBinaryPath');
  const before = server();
  await python(['scripts/sync_slint_lsp.py']);
  await wait(1000);
  if (server() === before) return;
  const answer = await window.showInformationMessage(
    'The Slint preview has a new language server.',
    'Reload Window',
  );
  if (answer) commands.executeCommand('workbench.action.reloadWindow');
}

function activate(context) {
  const keep = (...things) => context.subscriptions.push(...things);
  for (const name of Object.keys(ACTIONS))
    keep(commands.registerCommand(`pubmote.${name}`, () => perform(name)));
  // Also while another action works.
  keep(commands.registerCommand('pubmote.stopSimulator', () => stop('Simulator')));
  keep(tasks.onDidStartTask(() => changed.fire()), tasks.onDidEndTask(() => changed.fire()));

  const view = window.createTreeView('pubmote.remote', {
    treeDataProvider: {
      onDidChangeTreeData: changed.event,
      getChildren: rows,
      getTreeItem: (item) => item,
    },
  });
  keep(changed, view, watch());

  const bar = ['board', 'port', 'build', 'flash', 'flashMonitor', 'monitor'].map((name, index) => {
    const item = window.createStatusBarItem(
      `pubmote.${name}`,
      vscode.StatusBarAlignment.Left,
      10 - index / 10,
    );
    const [, label, icon, tooltip] = ROWS.find((action) => action[0] === name) ?? [];
    Object.assign(item, {
      name: `Pubmote: ${label ?? name}`,
      command: `pubmote.${name}`,
      text: `$(${icon})`,
      tooltip: `${label}: ${tooltip}`,
    });
    item.show();
    return item;
  });
  const showState = () => {
    const board = state.board?.split('_')[0] ?? 'Pubmote';
    bar[0].text = busy ? `$(sync~spin) ${busy}` : `$(circuit-board) ${board}`;
    bar[0].tooltip = state.boards[state.board] ?? 'Choose the board';
    bar[1].text = `$(plug) ${portText()}`;
    bar[1].tooltip = `${state.ports.find((port) => port.device === knownPort())?.description ?? 'Remote'}. Click to choose the port`;
  };
  keep(...bar, changed.event(showState));
  showState();
  syncSlint().catch((error) =>
    window.showWarningMessage(`The Slint preview may not work: ${error.message}`),
  );
  return perform('refresh');
}

module.exports = { activate };
