import { debounce } from "lodash-es";
import {
  forwardRef,
  memo,
  useCallback,
  useContext,
  useEffect,
  useImperativeHandle,
  useRef,
} from "react";
import { Connection, useSocketState } from "../../utils/connection";
import { Addons, GHOSTTY_VT_VERSION, createTerminal, setKeyHandler } from "../../utils/Terminal";
import { CommandEditor } from "./CommandEditor";
import "./MyTerminal.css";

import {
  Terminal,
  usePatchTerminal,
  useDeleteTerminal,
  useCloneTerminal,
  setTerminalMinimized,
} from "../../services/terminals";
import type { ITheme, Terminal as TerminalView } from "ghostty-web";
import { useState } from "react";
import { Project } from "../../services/project";
import { connectConnection } from "../../services/connections";
import { createPortal } from "react-dom";
import { BsArrowRepeat, BsGear, BsTerminal, BsArrowUp, BsArrowDown, BsChevronUp, BsChevronDown, BsClipboard, BsDashLg, BsPlay, BsWindowStack } from "react-icons/bs";
import { FiCopy } from "react-icons/fi";
import { ShellScript, useGetProjectScripts } from "../../services/shellScript";
import { ShellScriptExecution } from "./ShellScriptExecution";
import { ContextMenuContextProvider, ItemType } from "../Project/Project";
import { hasSomeParentTheClass } from "../../utils/dom";
import { Drawer } from "../components/Drawer";
import { CommandMarks, trackCommands } from "../../utils/commandMarks";
import type { ScreenMarks } from "../../utils/commandText";
import { reportError, showInfo } from "../../utils/notify";
import { shellQuote, uploadFile } from "../../utils/upload";
import { BusEvent, focusIsForTerminal, useBusEvent } from "../../services/bus";

/** Terminal context menus opened so far (one menu is open at a time, for any terminal). */
let menuOpenCount = 0;

/** Copy without the clipboard API too (it needs a secure page: not plain http on a LAN). */
function copyText(text: string) {
  const fallback = () => {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    document.execCommand("copy");
    area.remove();
  };
  if (navigator?.clipboard?.writeText) navigator.clipboard.writeText(text).catch(fallback);
  else fallback();
}

const NO_MARKS =
  "No commands are marked in this terminal yet. zsh, bash and fish mark them once the terminal is started or reloaded with this version (not on Windows servers yet).";

/** Buffer line under a mouse position, if it's over the terminal's text. */
function lineAt(term: TerminalView, clientY: number) {
  const screen = term.element;
  if (!screen) return undefined;
  const rect = screen.getBoundingClientRect();
  const row = Math.floor((clientY - rect.top) / (rect.height / term.rows));
  if (row < 0 || row >= term.rows) return undefined;
  return term.buffer.active.viewportY + row;
}

function convertToITheme(theme?: ITheme) {
  if (!theme) return {};
  return {
    ...theme,
    // @ts-ignore
    magenta: theme.magenta || theme.purple,
    // @ts-ignore
    cursor: theme.cursor || theme.cursorColor,
  };
}

const settingsFormStyle = { display: 'flex', flexDirection: 'column', gap: '1.25rem', padding: '1.5rem' } as React.CSSProperties;
const settingsRowStyle = { display: 'grid', gridTemplateColumns: '1fr 1fr', alignItems: 'center', gap: '1rem' } as React.CSSProperties;
const settingsLabelStyle = { fontSize: '13px', color: '#333' } as React.CSSProperties;
const settingsInputStyle = { padding: '6px 10px', fontSize: '13px', border: '1px solid #ccc', borderRadius: '4px', outline: 'none', background: '#fff' } as React.CSSProperties;
const settingsTextareaStyle = { ...settingsInputStyle, fontFamily: 'Menlo, Consolas, monospace', minHeight: '80px', resize: 'vertical' as const } as React.CSSProperties;

function TerminalSettingsForm({ terminal, patchTerminal, error }: { terminal: Terminal; patchTerminal: (v: any) => void; error: any }) {
  const [values, setValues] = useState({ ...terminal });
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  // Changes not saved yet; several fields edited within the delay are saved together.
  const pendingRef = useRef<Record<string, string>>({});
  const flush = useCallback(() => {
    if (timerRef.current) clearTimeout(timerRef.current);
    timerRef.current = null;
    const pending = pendingRef.current;
    pendingRef.current = {};
    if (Object.keys(pending).length) patchTerminal(pending);
  }, [patchTerminal]);
  // Save what's pending when the settings close.
  const flushRef = useRef(flush);
  flushRef.current = flush;
  useEffect(() => () => flushRef.current(), []);

  const set = (key: string, value: string) => {
    setValues((current) => ({ ...current, [key]: value }) as any);
    pendingRef.current[key] = value;
    if (timerRef.current) clearTimeout(timerRef.current);
    timerRef.current = setTimeout(flush, 1000);
  };

  return (
    <div style={settingsFormStyle}>
      <div style={settingsRowStyle}>
        <label style={settingsLabelStyle}>Terminal Title</label>
        <input style={settingsInputStyle} placeholder="Terminal Title" value={(values as any).title || ''} onChange={(e) => set('title', e.target.value)} />
      </div>
      <div style={settingsRowStyle}>
        <label style={settingsLabelStyle}>Shell Location</label>
        <input style={settingsInputStyle} placeholder="/usr/bin/bash" value={(values as any).shell || ''} onChange={(e) => set('shell', e.target.value)} />
      </div>
      <div style={settingsRowStyle}>
        <label style={settingsLabelStyle}>Main Command</label>
        <input style={settingsInputStyle} placeholder="like 'npm run start'" value={(values as any).mainCommand || ''} onChange={(e) => set('mainCommand', e.target.value)} />
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: '0.5rem' }}>
        <label style={settingsLabelStyle}>Startup Command</label>
        <textarea style={settingsTextareaStyle} placeholder="command that you run always at start" value={(values as any).startupCommands || ''} onChange={(e) => set('startupCommands', e.target.value)} />
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: '0.5rem' }}>
        <label style={settingsLabelStyle}>Startup Environment Variables</label>
        <textarea style={settingsTextareaStyle} placeholder="Yaml syntax (KEY: VALUE)" value={(values as any).startupEnvironmentVariables || ''} onChange={(e) => set('startupEnvironmentVariables', e.target.value)} />
      </div>
      {error && <div style={{ color: '#e00', fontSize: '12px', padding: '6px 10px', background: '#fff0f0', border: '1px solid #fcc', borderRadius: '4px' }}>{error?.message}</div>}
    </div>
  );
}

type Props = {
  /** Local project: display settings (theme, font) and shell scripts come from here. */
  project: Project;
  terminal: Terminal;
  /** Id of the project on the terminal's own server (differs from project.id for remote terminals). */
  projectId: number;
  /** Connection the terminal lives on; every terminal message goes through it. */
  conn: Connection;
  /** Shown as a badge for remote terminals. */
  connectionLabel?: string;
  commandToExecute: string;
  setCommandToExecute: (_: string) => void;
};

export type MyTerminalHandle = {
  fit: () => void;
  /** Run one of the terminal's actions ("restart", "clone", ...). */
  run: (command: string) => void;
  /** Put the terminal's items in the context menu that is opening. */
  showMenu: () => void;
};

/** The action buttons on a terminal's title bar, and on its chip while minimized. */
export function TerminalActions({ run, minimized }: { run: (command: string) => void; minimized?: boolean }) {
  return (
    <div className="terminal-actions">
      {!minimized && (
        <button title="Minimize" onClick={() => run("minimize")}>
          <BsDashLg />
        </button>
      )}
      <button title="Reload" onClick={() => run("restart")}>
        <BsArrowRepeat />
      </button>
      <button title="Clone" onClick={() => run("clone")}>
        <FiCopy />
      </button>
      <button title="Settings" onClick={() => run("settings")}>
        <BsGear />
      </button>
      <button title="Close" onClick={() => run("delete")}>
        &#x2715;
      </button>
    </div>
  );
}

export const MyTerminal = memo(
  forwardRef<MyTerminalHandle, Props>(
    (
      {
        terminal,
        projectId,
        conn,
        connectionLabel,
        project,
        commandToExecute,
        setCommandToExecute,
      },
      ref,
    ) => {
      const [isPatching, setIsPatching] = useState(false);
      const { mutate: patchTerminal, error } = usePatchTerminal(projectId, terminal.id, {}, conn);
      const [socketState] = useSocketState(conn);
      /** Skip the waits between attempts: the ssh connection's (server) and this socket's. */
      const reconnectNow = useCallback(() => {
        if (!conn.isLocal) connectConnection(Number(conn.id)).catch(reportError("Could not reconnect"));
        conn.reconnectNow();
      }, [conn]);

      const [editorCommand, setEditorCommand] = useState("");
      const [searchValue, setSearchValue] = useState("");
      const [isCommandEditorVisible, setIsCommandEditorVisible] = useState(false);
      const { mutate: cloneTerminal } = useCloneTerminal(projectId, {}, conn);
      const { data: projectScripts, refetch: refetchScripts } = useGetProjectScripts(project.id);
      const [executionScript, setExecutionScript] = useState<ShellScript | null>(null);
      const { mutate: deleteTerminal } = useDeleteTerminal(projectId, terminal.id, {}, conn);
      const containerRef = useRef<HTMLDivElement>(null);
      const viewRef = useRef<HTMLDivElement>(null);

      const executeCommand = useCallback(
        (command: string) => {
          switch (command) {
            case "restart":
              patchTerminal({ restart: true });
              break;
            case "clone":
              cloneTerminal({ id: terminal.id, terminal: {} });
              break;
            case "settings":
              setIsPatching(true);
              break;
            case "delete":
              deleteTerminal();
              break;
            case "minimize":
              setTerminalMinimized(conn, projectId, terminal.id, true);
              break;
            case "restore":
              setTerminalMinimized(conn, projectId, terminal.id, false);
              break;
            case "main":
              if (!terminal.mainCommand?.trim()) {
                showInfo("This terminal has no main command: set one in its settings");
                break;
              }
              conn.fetch("post:terminal-command", {
                data: { command: terminal.mainCommand + "\r\n", terminalId: terminal.id },
                forget: true,
                // Not later, when the terminal is connected again.
                dropIfClosed: true,
                namespace: "terminal",
              });
              break;
            case "editor":
              setIsCommandEditorVisible(true);
              break;
          }
        },
        [
          cloneTerminal,
          setIsPatching,
          deleteTerminal,
          patchTerminal,
          setIsCommandEditorVisible,
          terminal.id,
          terminal.mainCommand,
          conn,
          projectId,
        ],
      );

      // Stable ref so useEffects don't re-run when executeCommand changes
      const executeCommandRef = useRef(executeCommand);
      executeCommandRef.current = executeCommand;

      useEffect(() => {
        if (commandToExecute) {
          executeCommand(commandToExecute);
          setCommandToExecute("");
        }
      }, [commandToExecute, executeCommand, setCommandToExecute]);

      const stateRef = useRef<{ term: TerminalView; addons: Addons; marks: CommandMarks } | null>(null);

      // `ui/focus` (e.g. sent by Hammerspoon after switching desktops): focus and flash.
      const [flash, setFlash] = useState(false);
      const focusAndFlash = useCallback(() => {
        stateRef.current?.term.focus();
        containerRef.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
        setFlash(true);
        setTimeout(() => setFlash(false), 1200);
      }, []);
      const minimized = !!terminal.minimized;
      const onFocusEvent = useCallback(
        (event: BusEvent) => {
          if (!focusIsForTerminal(event.data, conn, terminal.id)) return;
          // Restoring focuses it (below), once it's shown.
          if (minimized) setTerminalMinimized(conn, projectId, terminal.id, false);
          else focusAndFlash();
        },
        [conn, terminal.id, projectId, minimized, focusAndFlash],
      );
      useBusEvent("ui/focus", onFocusEvent);
      // Just restored (from the dock, `ui/focus` or another window): focus it once it's laid out.
      const wasMinimizedRef = useRef(minimized);
      useEffect(() => {
        const restored = wasMinimizedRef.current && !minimized;
        wasMinimizedRef.current = minimized;
        if (!restored) return;
        const frame = requestAnimationFrame(focusAndFlash);
        return () => cancelAnimationFrame(frame);
      }, [minimized, focusAndFlash]);
      /** Buffer line that was right-clicked: "Copy command output" copies that command. */
      const contextLineRef = useRef<number | undefined>(undefined);
      const commandAction = useCallback(async (action: "previous" | "next" | "copy") => {
        const current = stateRef.current;
        if (!current) return;
        const { term, marks } = current;
        term.focus();
        if (!(await marks.refresh())) return showInfo(NO_MARKS);
        if (action === "previous") {
          if (!marks.previous()) showInfo("No earlier command");
        } else if (action === "next") {
          marks.next();
        } else {
          const output = marks.outputAt(contextLineRef.current);
          if (!output) return showInfo("No command output here");
          if (!output.text) return showInfo("That command printed nothing");
          copyText(output.text);
          const lines = output.text.split("\n").length;
          showInfo(`Copied command output (${lines} line${lines === 1 ? "" : "s"})`);
        }
      }, []);

      // Files dropped on the terminal: upload them to its server, paste their paths.
      const [dropping, setDropping] = useState(false);
      const hasFiles = (e: React.DragEvent) => Array.from(e.dataTransfer.types).includes("Files");
      const onDragOver = (e: React.DragEvent) => {
        if (!hasFiles(e)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
        setDropping(true);
      };
      const onDragLeave = (e: React.DragEvent) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropping(false);
      };
      const onDrop = (e: React.DragEvent) => {
        if (!hasFiles(e)) return;
        e.preventDefault();
        setDropping(false);
        // Folders arrive as files too (that can't be read): leave them out.
        const items = Array.from(e.dataTransfer.items).filter((item) => item.kind === "file");
        const isFolder = (i: number) => !!items[i]?.webkitGetAsEntry?.()?.isDirectory;
        const all = Array.from(e.dataTransfer.files);
        const files = all.filter((_, i) => !isFolder(i));
        if (files.length < all.length) showInfo("Folders can't be dropped, only files");
        if (!files.length) return;
        const total = files.reduce((sum, f) => sum + f.size, 0);
        if (total > 5 * 1024 * 1024) showInfo(`Uploading ${files.length === 1 ? files[0].name : `${files.length} files`}…`);
        (async () => {
          const paths: string[] = [];
          for (const file of files) paths.push(await uploadFile(conn, file));
          const current = stateRef.current;
          if (!current) return;
          // Like dropping a file on a native terminal: the paths as pasted text.
          current.term.paste(paths.map(shellQuote).join(" ") + " ");
          current.term.focus();
        })().catch(reportError("Could not upload the file"));
      };

      // The terminal's context menu items, for a list of scripts. Minimized, there is no
      // screen to jump around in.
      const menuItems = useCallback(
        (scripts: ShellScript[] | undefined) =>
          [
            ...(minimized
              ? []
              : [
                  {
                    heading: "Commands",
                    title: "Go to previous command",
                    icon: <BsChevronUp style={{ verticalAlign: "middle" }} />,
                    onClick: () => commandAction("previous"),
                  },
                  {
                    title: "Go to next command",
                    icon: <BsChevronDown style={{ verticalAlign: "middle" }} />,
                    onClick: () => commandAction("next"),
                  },
                  {
                    title: "Copy command output",
                    icon: <BsClipboard style={{ verticalAlign: "middle" }} />,
                    onClick: () => commandAction("copy"),
                  },
                ]),
            {
              heading: "Terminal Actions",
              title: "Reload Terminal",
              icon: <BsArrowRepeat style={{ verticalAlign: "middle" }} />,
              onClick: () => executeCommandRef.current("restart"),
            },
            {
              title: "Run Main Command",
              icon: <BsPlay style={{ verticalAlign: "middle" }} />,
              onClick: () => executeCommandRef.current("main"),
            },
            {
              title: "Clone Terminal",
              icon: <FiCopy style={{ verticalAlign: "middle" }} />,
              onClick: () => executeCommandRef.current("clone"),
            },
            {
              title: "Terminal Settings",
              icon: <BsGear style={{ verticalAlign: "middle" }} />,
              onClick: () => executeCommandRef.current("settings"),
            },
            minimized
              ? {
                  title: "Restore Terminal",
                  icon: <BsWindowStack style={{ verticalAlign: "middle" }} />,
                  onClick: () => executeCommandRef.current("restore"),
                }
              : {
                  title: "Minimize Terminal",
                  icon: <BsDashLg style={{ verticalAlign: "middle" }} />,
                  onClick: () => executeCommandRef.current("minimize"),
                },
            {
              title: "Execute Shell Script",
              icon: <BsTerminal style={{ verticalAlign: "middle" }} />,
              children: scripts?.map((script) => {
                return {
                  key: script.id,
                  title: script.name,
                  icon: <BsTerminal style={{ verticalAlign: "middle" }} />,
                  onClick: () => {
                    setExecutionScript(script);
                  },
                };
              }),
              placeholder: "Please create a shell script first.",
            },
          ] as ItemType[],
        [commandAction, minimized],
      );

      const contextMenuContextProvider = useContext(ContextMenuContextProvider);
      const [state, setState] = useState<{ term: TerminalView; addons: Addons; marks: CommandMarks } | null>(null);
      stateRef.current = state;

      const showMenu = () => {
        contextMenuContextProvider.addItems(menuItems(projectScripts), "child");
        // Scripts may have changed in another window: show the saved ones once fetched,
        // unless another terminal's menu was opened meanwhile.
        const opened = ++menuOpenCount;
        refetchScripts().then(({ data }) => {
          if (opened === menuOpenCount && data) contextMenuContextProvider.addItems(menuItems(data), "child");
        });
      };
      const showMenuRef = useRef(showMenu);
      showMenuRef.current = showMenu;

      // Context menu on right-click
      useEffect(() => {
        if (!state || !containerRef.current) return;
        const el = containerRef.current;
        const temp = (e: MouseEvent) => {
          contextLineRef.current = lineAt(state.term, e.clientY);
          showMenuRef.current();
        };
        el.addEventListener("contextmenu", temp, true);
        return () => {
          el.removeEventListener("contextmenu", temp, true);
        };
      }, [state]);

      // Theme changes
      useEffect(() => {
        if (!state) return;
        state.term.options.theme = convertToITheme(project.terminalTheme);
      }, [project.terminalTheme, state]);


      // For the parent: the chip of a minimized terminal has its actions and menu.
      useImperativeHandle(
        ref,
        () => ({
          fit() {
            if (!state) return;
            state.addons.fit.fit();
          },
          run: (command) => executeCommandRef.current(command),
          showMenu: () => showMenuRef.current(),
        }),
        [state],
      );

      const [searchBar, setSearchBar] = useState(false);

      const showSearchBarOnKeyboard = useCallback(
        (event: KeyboardEvent | React.KeyboardEvent<HTMLInputElement>) => {
          if (
            (event.ctrlKey || event.metaKey) &&
            event.code === "KeyF" &&
            event.type === "keydown"
          ) {
            setSearchBar(true);
            event.preventDefault();
            return true;
          }
        },
        [],
      );

      const searchNextOrPrevious = useCallback(
        (event: KeyboardEvent | React.KeyboardEvent<HTMLInputElement>) => {
          if (event.key === "Escape") {
            state?.term.focus();
            return;
          }
          if (event.key !== "Enter" || !searchValue || !state?.addons) return;
          if (event.shiftKey) {
            state.addons.search.findPrevious(searchValue);
          } else state.addons.search.findNext(searchValue);
        },
        [searchValue, state?.addons, state?.term],
      );

      // Track drawer state in refs so the key handler doesn't need to re-attach
      const drawerOpenRef = useRef(false);
      drawerOpenRef.current = isPatching || isCommandEditorVisible || !!executionScript;

      // Keyboard handler for copy and search
      useEffect(() => {
        const term = state?.term;
        if (!term) return;
        setKeyHandler(term, (event) => {
          // Block all input when a drawer is open
          if (drawerOpenRef.current) return false;
          if (event.ctrlKey && event.code === "KeyC" && event.type === "keydown") {
            const selection = term.getSelection();
            if (selection) {
              copyText(selection);
              event.preventDefault();
              return false;
            }
          }
          if (showSearchBarOnKeyboard(event) === true) return false;
          if (event.key === "Escape" && searchBar) {
            setSearchBar(false);
            return false;
          }
          return true;
        });
      }, [showSearchBarOnKeyboard, state?.term, searchBar]);

      // The terminal view in our container div
      useEffect(() => {
        if (!project || !viewRef.current) return;

        const container = viewRef.current;
        // The screen as the server's emulator holds it: restored exactly when this view's
        // engine is the same libghostty-vt version. Servers without an emulator (Windows)
        // send none, and the view starts empty.
        const screen = terminal.screen;
        const snapshot =
          screen && screen.libVersion === GHOSTTY_VT_VERSION
            ? Uint8Array.from(atob(screen.data), (c) => c.charCodeAt(0))
            : undefined;
        const { term, addons } = createTerminal(container, {
          fontSize: project.fontSize,
          scrollback: project.scrollback || 10000,
          theme: convertToITheme(project.terminalTheme),
          ...(snapshot && { snapshot }),
        });
        if (screen && !snapshot) {
          term.write(
            `\x1b[2m[The server keeps this screen with libghostty-vt ${screen.libVersion}, this view has ${GHOSTTY_VT_VERSION}: update both to restore it.]\x1b[0m\r\n`,
          );
        }
        const marks = trackCommands(term, container, () =>
          conn.fetch<ScreenMarks | null>("get:terminal-marks", {
            data: { terminalId: terminal.id },
            namespace: "terminal",
            dropIfClosed: true,
          }),
        );

        // Click handler for command editor
        const onClick = (e: MouseEvent) => {
          const target = e.target as HTMLElement | null;
          if (!e.metaKey) return;
          if (hasSomeParentTheClass(target, "searchBar")) return;
          executeCommandRef.current("editor");
        };
        container.addEventListener("click", onClick);

        // Keep the PTY size in sync with the visible terminal.
        let lastSentSize = "";
        const sendSize = (force = false) => {
          const size = `${term.cols}x${term.rows}`;
          if (!force && size === lastSentSize) return;
          lastSentSize = size;
          conn.fetch(`patch:terminal`, {
            data: {
              id: terminal.id,
              projectId,
              terminal: {
                meta: { cols: term.cols, rows: term.rows },
              },
            },
            forget: true,
            dropIfClosed: true,
            namespace: "terminal",
          });
        };
        const fit = () => {
          // Hidden or not laid out yet: fitting would produce a bogus size.
          if (!container.offsetWidth || !container.offsetHeight) return false;
          try {
            addons.fit.fit();
          } catch (e) {
            return false;
          }
          return true;
        };
        // Fit and always send the size, even if the view's size didn't change: the PTY may
        // have been (re)created with a default size (reconnect, server restart).
        const syncSize = () => {
          if (fit()) sendSize(true);
        };
        const sendSizeDebounced = debounce(() => sendSize(), 200);
        term.onResize(sendSizeDebounced);

        // Live output, subscribed in the same task the snapshot was taken in so nothing
        // falls in between; output that arrived before this view existed (and isn't in
        // the snapshot) is delivered first.
        const unsubscribe = conn.onTerminalData(terminal.id, (data) => term.write(data), terminal.seq);

        // Send input to server
        term.onData((message: string) => {
          conn.fetch("post:terminal-command", {
            data: {
              command: message,
              terminalId: terminal.id,
            },
            forget: true,
            // Typing into a disconnected terminal must not run later.
            dropIfClosed: true,
            namespace: "terminal",
          });
        });

        setState({ term, addons, marks });

        // Once the layout has settled (grid placement, fonts): from the restored size to
        // the container's, reflowing the screen the way it would have live.
        let settleFrame: number | null = requestAnimationFrame(() => {
          settleFrame = requestAnimationFrame(() => {
            settleFrame = null;
            syncSize();
          });
        });
        // After a reconnect of the same socket.
        conn.addEventListener("open", syncSize);
        // When the window comes back (e.g. after sleep or being hidden).
        const onVisible = () => {
          if (document.visibilityState === "visible") syncSize();
        };
        document.addEventListener("visibilitychange", onVisible);

        // ResizeObserver to re-fit when container size changes
        let rafId: number | null = null;
        let wasHidden = !container.offsetWidth || !container.offsetHeight;
        const resizeObserver = new ResizeObserver(() => {
          if (rafId != null) cancelAnimationFrame(rafId);
          rafId = requestAnimationFrame(() => {
            rafId = null;
            const hidden = !container.offsetWidth || !container.offsetHeight;
            // Becoming visible again: the size may match the old one, send it anyway.
            if (wasHidden && !hidden) syncSize();
            else fit();
            wasHidden = hidden;
          });
        });
        resizeObserver.observe(container);

        return () => {
          unsubscribe();
          setState(null);
          resizeObserver.disconnect();
          if (rafId != null) cancelAnimationFrame(rafId);
          if (settleFrame != null) cancelAnimationFrame(settleFrame);
          conn.removeEventListener("open", syncSize);
          container.removeEventListener("click", onClick);
          document.removeEventListener("visibilitychange", onVisible);
          sendSizeDebounced.cancel();
          marks.dispose();
          term.dispose();
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
      }, [projectId, terminal.id, conn]);

      // Font size changes
      useEffect(() => {
        if (!project.fontSize || !state) return;
        state.term.options.fontSize = project.fontSize;
        state.addons.fit.fit();

        conn.fetch(`patch:terminal`, {
          data: {
            id: terminal.id,
            projectId,
            terminal: {
              meta: {
                cols: state.term.cols,
                rows: state.term.rows,
              },
            },
          },
          namespace: "terminal",
          forget: true,
        });
      }, [project.fontSize, terminal.id, state, projectId, conn]);

      // Search
      useEffect(() => {
        if (!state) return;
        if (searchValue) state.addons.search.findNext(searchValue);
        else state.addons.search.clear();
      }, [searchValue, state]);

      return (
        <div
          ref={containerRef}
          className={`terminal-panel${flash ? " terminal-panel--flash" : ""}`}
          onDragOver={onDragOver}
          onDragLeave={onDragLeave}
          onDrop={onDrop}
        >
          <div className="terminal-title-bar">
            <span className="terminal-title">
              {connectionLabel && (
                <span
                  className={`terminal-connection-badge terminal-connection-badge--${socketState}`}
                  title={socketState === "open" ? `Connected to ${connectionLabel}` : `${connectionLabel}: ${socketState}`}
                >
                  {connectionLabel}
                </span>
              )}
              {terminal.title || "Terminal"}
            </span>
            <TerminalActions run={executeCommand} />
          </div>
          <div ref={viewRef} className="terminal-body" />
          {dropping && (
            <div className="terminal-drop-overlay">
              Drop to upload {connectionLabel ? `to ${connectionLabel}` : "the file"} and paste its path (kept for a day)
            </div>
          )}
          {connectionLabel && socketState !== "open" && (
            <div className="terminal-offline-overlay">
              <span>Reconnecting to {connectionLabel}…</span>
              <button onClick={reconnectNow}>Reconnect now</button>
            </div>
          )}

          {searchBar &&
            viewRef.current &&
            createPortal(
              <div className="searchBar">
                <input
                  autoFocus
                  onChange={(e) => setSearchValue(e.target.value.trim())}
                  placeholder="Type to search"
                  onKeyDown={searchNextOrPrevious}
                />
                <button onClick={() => state?.addons.search.findPrevious(searchValue)}>
                  <BsArrowUp />
                </button>
                <button onClick={() => state?.addons.search.findNext(searchValue)}>
                  <BsArrowDown />
                </button>
                <button onClick={() => setSearchBar(false)}>&#x2715;</button>
              </div>,
              viewRef.current,
              terminal.title || undefined,
            )}

          <Drawer
            title="Execute Shell Script"
            open={!!executionScript}
            onClose={() => setExecutionScript(null)}
          >
            {executionScript && (
              <ShellScriptExecution
                script={executionScript}
                terminalId={terminal.id}
                conn={conn}
                onClose={() => setExecutionScript(null)}
              />
            )}
          </Drawer>
          <Drawer
            open={isCommandEditorVisible}
            onClose={() => setIsCommandEditorVisible(false)}
            title="Type Command Here"
          >
            {isCommandEditorVisible && (
              <CommandEditor
                value={editorCommand}
                onChange={setEditorCommand}
                onSubmit={(command) => {
                  conn.fetch("post:terminal-command", {
                    data: {
                      command: command + "\r\n",
                      terminalId: terminal.id,
                    },
                    forget: true,
                    namespace: "terminal",
                  });
                  setEditorCommand("");
                  setIsCommandEditorVisible(false);
                }}
              />
            )}
          </Drawer>
          <Drawer title="Terminal Settings" onClose={() => setIsPatching(false)} open={isPatching}>
            <TerminalSettingsForm terminal={terminal} patchTerminal={patchTerminal} error={error} />
          </Drawer>
        </div>
      );
    },
  ),
);
