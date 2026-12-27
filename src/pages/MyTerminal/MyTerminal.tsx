import { debounce } from "lodash-es";
import {
  forwardRef,
  memo,
  useCallback,
  useContext,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
} from "react";
import { Connection, useSocketState } from "../../utils/connection";
import { Addons, GHOSTTY_VT_VERSION, createTerminal } from "../../utils/Terminal";
import { CommandEditor } from "./CommandEditor";
import "./MyTerminal.css";

import {
  Terminal,
  usePatchTerminal,
  useDeleteTerminal,
  useGetTerminalCommands,
  useCloneTerminal,
  setTerminalMinimized,
} from "../../services/terminals";
import type { ITheme, Terminal as XTerm } from "ghostty-web";
import { useState } from "react";
import { Project } from "../../services/project";
import { connectConnection } from "../../services/connections";
import { createPortal } from "react-dom";
import { BsArrowRepeat, BsGear, BsTerminal, BsArrowUp, BsArrowDown, BsChevronUp, BsChevronDown, BsClipboard, BsDashLg } from "react-icons/bs";
import { FiCopy } from "react-icons/fi";
import { ShellScript, useGetProjectScripts } from "../../services/shellScript";
import { ShellScriptExecution } from "./ShellScriptExecution";
import { ContextMenuContextProvider, ItemType } from "../Project/Project";
import { hasSomeParentTheClass } from "../../utils/dom";
import { Drawer } from "../components/Drawer";
import { CommandMarks, trackCommands } from "../../utils/commandMarks";
import { splitAtSizes } from "../../utils/sizeMarkers";
import type { ScreenMarks } from "../../utils/commandText";
import { reportError, showInfo } from "../../utils/notify";
import { shellQuote, uploadFile } from "../../utils/upload";
import { BusEvent, focusIsForTerminal, itemIsForTerminal, useBusEvent, useBusItems } from "../../services/bus";

/** Short label for why a terminal needs you (bus item `data.kind`). */
const NEEDS_YOU_LABELS: Record<string, string> = {
  permission: "needs approval",
  question: "has a question",
  plan: "plan to review",
  done: "done",
  idle: "waiting",
  error: "error",
};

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
function lineAt(xterm: XTerm, clientY: number) {
  const screen = xterm.element;
  if (!screen) return undefined;
  const rect = screen.getBoundingClientRect();
  const row = Math.floor((clientY - rect.top) / (rect.height / xterm.rows));
  if (row < 0 || row >= xterm.rows) return undefined;
  return xterm.buffer.active.viewportY + row;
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
/** Turn off every mouse reporting mode (X10, normal, highlight, button, any-event, encodings). */
const MOUSE_REPORTING_OFF =
  "\x1b[?9l\x1b[?1000l\x1b[?1001l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l";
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
        <label style={settingsLabelStyle}>Current Working Directory</label>
        <input style={settingsInputStyle} placeholder="Current Working Directory" value={(values as any).cwd || ''} onChange={(e) => set('cwd', e.target.value)} />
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
  mainCommandCounter: number;
  commandToExecute: string;
  setCommandToExecute: (_: string) => void;
};

export type MyTerminalHandle = {
  fit: () => void;
};

export const MyTerminal = memo(
  forwardRef<MyTerminalHandle, Props>(
    (
      {
        terminal,
        projectId,
        conn,
        connectionLabel,
        mainCommandCounter,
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
      const [commandQuery, setCommandQuery] = useState("");
      const [isCommandEditorVisible, setIsCommandEditorVisible] = useState(false);
      const { data } = useGetTerminalCommands(
        terminal.id,
        commandQuery,
        {
          initialData: [],
        },
        conn,
      );
      const { mutate: cloneTerminal } = useCloneTerminal(projectId, {}, conn);
      const { data: projectScripts } = useGetProjectScripts(project.id);
      const [executionScript, setExecutionScript] = useState<ShellScript | null>(null);
      const { mutate: deleteTerminal } = useDeleteTerminal(projectId, terminal.id, {}, conn);
      const containerRef = useRef<HTMLDivElement>(null);
      const xtermContainerRef = useRef<HTMLDivElement>(null);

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

      const stateRef = useRef<{ xterm: XTerm; addons: Addons; marks: CommandMarks } | null>(null);

      // Bus items published from this terminal that need the user (e.g. Claude waiting).
      const busItems = useBusItems();
      const needsYou = useMemo(
        () => busItems.filter((i) => i.data?.state === "needs_input" && itemIsForTerminal(i, conn, terminal.id)),
        [busItems, conn, terminal.id],
      );
      // `ui/focus` (e.g. sent by Hammerspoon after switching desktops): focus and flash.
      const [flash, setFlash] = useState(false);
      const focusAndFlash = useCallback(() => {
        stateRef.current?.xterm.focus();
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
        const { xterm, marks } = current;
        xterm.focus();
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
          current.xterm.paste(paths.map(shellQuote).join(" ") + " ");
          current.xterm.focus();
        })().catch(reportError("Could not upload the file"));
      };

      const data2 = useMemo(
        () =>
          [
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
            {
              heading: "Terminal Actions",
              title: "Reload Terminal",
              icon: <BsArrowRepeat style={{ verticalAlign: "middle" }} />,
              onClick: () => executeCommandRef.current("restart"),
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
            {
              title: "Minimize Terminal",
              icon: <BsDashLg style={{ verticalAlign: "middle" }} />,
              onClick: () => executeCommandRef.current("minimize"),
            },
            {
              title: "Execute Shell Script",
              icon: <BsTerminal style={{ verticalAlign: "middle" }} />,
              children: projectScripts?.map((script) => {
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
        [projectScripts, commandAction],
      );

      const contextMenuContextProvider = useContext(ContextMenuContextProvider);
      const [state, setState] = useState<{ xterm: XTerm; addons: Addons; marks: CommandMarks } | null>(null);
      stateRef.current = state;

      // Context menu on right-click
      useEffect(() => {
        if (!state || !containerRef.current) return;
        const el = containerRef.current;
        const temp = (e: MouseEvent) => {
          contextLineRef.current = lineAt(state.xterm, e.clientY);
          contextMenuContextProvider.addItems(data2, "child");
        };
        el.addEventListener("contextmenu", temp, true);
        return () => {
          el.removeEventListener("contextmenu", temp, true);
        };
      }, [data2, state]);

      // Theme changes
      useEffect(() => {
        if (!state) return;
        state.xterm.options.theme = convertToITheme(project.terminalTheme);
      }, [project.terminalTheme, state]);

      // Main command execution
      useEffect(() => {
        if (mainCommandCounter === 0 || terminal.mainCommand == null) return;
        conn.fetch("post:terminal-command", {
          data: {
            command: terminal.mainCommand + "\r\n",
            terminalId: terminal.id,
          },
          forget: true,
          namespace: "terminal",
        });
      }, [mainCommandCounter, terminal.id, terminal.mainCommand, conn]);


      // Expose fit method to parent
      useImperativeHandle(
        ref,
        () => ({
          fit() {
            if (!state) return;
            state.addons.fit.fit();
          },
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
            state?.xterm.focus();
            return;
          }
          if (event.key !== "Enter" || !searchValue || !state?.addons) return;
          if (event.shiftKey) {
            state.addons.search.findPrevious(searchValue);
          } else state.addons.search.findNext(searchValue);
        },
        [searchValue, state?.addons, state?.xterm],
      );

      // Track drawer state in refs so the key handler doesn't need to re-attach
      const drawerOpenRef = useRef(false);
      drawerOpenRef.current = isPatching || isCommandEditorVisible || !!executionScript;

      // Keyboard handler for copy and search
      useEffect(() => {
        const xterm = state?.xterm;
        if (!xterm) return;
        xterm.attachCustomKeyEventHandler((event) => {
          // Block all input when a drawer is open
          if (drawerOpenRef.current) return false;
          if (event.ctrlKey && event.code === "KeyC" && event.type === "keydown") {
            const selection = xterm.getSelection();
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
      }, [showSearchBarOnKeyboard, state?.xterm, searchBar]);

      // Initialize xterm in our container div
      useEffect(() => {
        if (!project || !xtermContainerRef.current) return;

        const container = xtermContainerRef.current;
        // The screen as the server's emulator holds it: restored exactly when this view's
        // engine is the same libghostty-vt version.
        const screen = terminal.screen;
        const snapshot =
          screen && screen.libVersion === GHOSTTY_VT_VERSION
            ? Uint8Array.from(atob(screen.data), (c) => c.charCodeAt(0))
            : undefined;
        const { xterm, addons } = createTerminal(container, {
          fontSize: project.fontSize,
          scrollback: project.scrollback || 10000,
          theme: convertToITheme(project.terminalTheme),
          ...(snapshot && { snapshot }),
        });
        if (screen && !snapshot) {
          xterm.write(
            `\x1b[2m[The server keeps this screen with libghostty-vt ${screen.libVersion}, this view has ${GHOSTTY_VT_VERSION}: update both to restore it.]\x1b[0m\r\n`,
          );
        }
        const marks = trackCommands(xterm, container, () =>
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

        // Restored logs are replayed until this is false. The view answers queries in them
        // (background colour, cursor position, device attributes, as Claude Code sends)
        // when it parses them, which is later; those answers must not be typed into the
        // shell, so input is ignored until the replay has been parsed. The view isn't
        // fitted to its container meanwhile: the replay sets the sizes.
        let replaying = true;
        let disposed = false;

        // Keep the PTY size in sync with the visible terminal.
        let lastSentSize = "";
        const sendSize = (force = false) => {
          // The replay resizes the view to past sizes; those aren't the PTY's.
          if (replaying) return;
          const size = `${xterm.cols}x${xterm.rows}`;
          if (!force && size === lastSentSize) return;
          lastSentSize = size;
          conn.fetch(`patch:terminal`, {
            data: {
              id: terminal.id,
              projectId,
              terminal: {
                meta: { cols: xterm.cols, rows: xterm.rows },
              },
            },
            forget: true,
            dropIfClosed: true,
            namespace: "terminal",
          });
        };
        const fit = () => {
          if (replaying) return false;
          // Hidden or not laid out yet: fitting would produce a bogus size.
          if (!container.offsetWidth || !container.offsetHeight) return false;
          try {
            addons.fit.fit();
          } catch (e) {
            return false;
          }
          return true;
        };
        // Fit and always send the size, even if xterm's size didn't change: the PTY may
        // have been (re)created with a default size (reconnect, server restart).
        const syncSize = () => {
          if (fit()) sendSize(true);
        };
        const sendSizeDebounced = debounce(() => sendSize(), 200);
        xterm.onResize(sendSizeDebounced);

        // Live output that arrives during the replay waits for it.
        const pendingLive: string[] = [];
        const finishReplay = () => {
          if (disposed) return;
          replaying = false;
          // Replayed output may have switched on mouse reporting for a program that is no
          // longer running (e.g. the shell was restarted); mouse moves would then type
          // escape codes into the shell. Mouse-driven programs normally use the alternate
          // screen, so mouse reporting on the normal screen after a replay is stale.
          // (Servers also emit a reset whenever they start a new shell.)
          if (xterm.modes.mouseTrackingMode !== "none" && xterm.buffer.active.type === "normal") {
            xterm.write(MOUSE_REPORTING_OFF);
          }
          pendingLive.splice(0).forEach((data) => xterm.write(data));
          // From the restored size to the container's: the view reflows the screen the way
          // it would have live.
          syncSize();
        };
        // Servers without an emulator (Windows) send saved output instead: replay it at the
        // sizes it was written at (see sizeMarkers.ts). The view resizes at once but may
        // parse writes later, so each resize waits for the output before it.
        const segments = screen ? [] : splitAtSizes(terminal.logs?.map(({ log }) => log).join("") ?? "");
        const replay = (index: number) => {
          if (disposed) return;
          const segment = segments[index];
          if (!segment) return finishReplay();
          if (segment.size) xterm.resize(segment.size.cols, segment.size.rows);
          xterm.write(segment.data, () => replay(index + 1));
        };
        replay(0);
        // Live output, subscribed in the same task the snapshot was taken in so nothing
        // falls in between; output that arrived before this view existed (and isn't in
        // the snapshot) is delivered first.
        const unsubscribe = conn.onTerminalData(
          terminal.id,
          (data) => (replaying ? pendingLive.push(data) : xterm.write(data)),
          terminal.seq,
        );

        // Send input to server
        xterm.onData((message: string) => {
          if (replaying) return;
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

        setState({ xterm, addons, marks });

        // Once the layout has settled (grid placement, fonts).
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
          disposed = true;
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
          xterm.dispose();
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
      }, [projectId, terminal.id, conn]);

      // Font size changes
      useEffect(() => {
        if (!project.fontSize || !state) return;
        state.xterm.options.fontSize = project.fontSize;
        state.addons.fit.fit();

        conn.fetch(`patch:terminal`, {
          data: {
            id: terminal.id,
            projectId,
            terminal: {
              meta: {
                cols: state.xterm.cols,
                rows: state.xterm.rows,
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
          className={`terminal-panel${needsYou.length ? " terminal-panel--needs-you" : ""}${flash ? " terminal-panel--flash" : ""}`}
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
              {needsYou.length > 0 && (
                <span
                  className={`terminal-needs-you${needsYou.every((i) => i.stale) ? " terminal-needs-you--stale" : ""}`}
                  title={needsYou
                    .map((i) => [i.data?.title, i.data?.detail].filter(Boolean).join(": ") + (i.stale ? " (connection down, may be out of date)" : ""))
                    .join("\n")}
                >
                  🔔 {NEEDS_YOU_LABELS[needsYou[needsYou.length - 1].data?.kind] || "needs you"}
                </span>
              )}
            </span>
            <div className="terminal-actions">
              <button title="Minimize" onClick={() => executeCommand("minimize")}>
                <BsDashLg />
              </button>
              <button title="Reload" onClick={() => executeCommand("restart")}>
                <BsArrowRepeat />
              </button>
              <button title="Clone" onClick={() => executeCommand("clone")}>
                <FiCopy />
              </button>
              <button title="Settings" onClick={() => executeCommand("settings")}>
                <BsGear />
              </button>
              <button title="Close" onClick={() => executeCommand("delete")}>
                &#x2715;
              </button>
            </div>
          </div>
          <div ref={xtermContainerRef} className="terminal-body" />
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
            xtermContainerRef.current &&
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
              xtermContainerRef.current,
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
                suggestions={(data || []).map((command) => command.command)}
                onChange={(value, typed) => {
                  setEditorCommand(value);
                  if (typed) setCommandQuery(value);
                }}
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
