import { createRef, lazy, ReactNode, RefObject, Suspense, useCallback, useEffect, useReducer, useRef, useState } from "react";
import { createContext } from "react";
import { getTerminalQueryKey, setTerminalMinimized, Terminal, useGetTerminals } from "../../services/terminals";
import {
  usePutProject,
  usePatchProject,
  Project,
  PatchProjectRequest,
  PostProjectRequest,
  useGetProject,
} from "../../services/project";
import { MyTerminal, MyTerminalHandle, TerminalActions } from "../MyTerminal/MyTerminal";
import "./Project.css";
import { useQueryClient } from "@tanstack/react-query";
import { pool } from "../../utils/connection";
import { updateCached } from "../../utils/reactQueryPlus/cache";
import { useTerminalBroadcasts } from "../../services/terminalBroadcasts";
import {
  connectConnection,
  useConnectionStatuses,
  useGetConnections,
  useGetProjectRemotes,
} from "../../services/connections";
import { reportError } from "../../utils/notify";
import { RemoteBroadcasts, RemotePlaceholder, useRemoteTerminals } from "./remoteTerminals";
import ConnectionsDrawer from "../Connections/ConnectionsDrawer";
import { useNavigate, useParams } from "react-router-dom";

import ProjectForm from "./Form";
import ShellScriptComponent from "./ShellScript";
const ContextMenu = lazy(() => import("./ContextMenu"));

// const Draggable = (({ children }: { children: ReactNode }) => {}) as any
export type ItemType = {
  icon: ReactNode;
  onClick: () => void;
  title: string;
  children?: ItemType[];
  child?: ReactNode;
  heading?: string;
  placeholder?: string;
  key?: string;
};
export type Coordinates = { x: number; y: number };

export const ContextMenuContextConsumer = createContext({
  items: new Map() as Map<string, ItemType[]>,
  id: 0,
  coordinates: undefined as Coordinates | undefined,
});
export const ContextMenuContextProvider = createContext({
  addItems: (_: ItemType[], _key: string) => {},
  setCoordinates: (_: Coordinates | undefined) => {},
  removeAllItems: () => {},
});
function Project2() {
  const { projectSlug = "" } = useParams<"projectSlug">() as {
    projectSlug: string;
    projectId?: number;
  };
  const { data: projectId } = usePutProject(projectSlug);
  const { data: project } = useGetProject(projectId);
  type State = { items: Map<string, ItemType[]>; id: number; coordinates: Coordinates | undefined };

  type Action =
    | {
        type: "set-coordinates";
        value: Coordinates | undefined;
      }
    | {
        type: "add";
        value: ItemType[];
        key: string;
      }
    | { type: "removeAll" };

  function reducer(state: State, action: Action): State {
    switch (action.type) {
      case "removeAll":
        let items = new Map();
        state.items.forEach((_, key) => items.set(key, []));
        return {
          ...state,
          id: state.id + 1,
          items,
        };
      case "set-coordinates":
        return {
          ...state,

          coordinates: action.value,
        };
      case "add":
        let items2 = new Map();
        state.items.forEach((value, key) => {
          if (key === action.key) items2.set(key, action.value);
          else items2.set(key, value);
        });

        return {
          ...state,
          items: items2,
          id: state.id + 1,
        };

      default: {
        return state;
      }
    }
  }
  const [contextMenuItems, setContextMenuItems] = useReducer(reducer, {
    items: new Map([
      ["child", []],

      ["parent", []],
    ]),
    id: 0,
    coordinates: undefined,
  });
  if (!project) return null;
  return (
    <ContextMenuContextProvider.Provider
      value={{
        setCoordinates: (coordinates: Coordinates | undefined) => {
          setContextMenuItems({
            type: "set-coordinates",
            value: coordinates,
          });
        },
        addItems: (newItems: ItemType[], key: string) => {
          setContextMenuItems({ value: newItems, type: "add", key });
        },
        removeAllItems: () => {
          setContextMenuItems({
            type: "removeAll",
          });
        },
      }}
    >
      <ContextMenuContextConsumer.Provider
        value={{
          ...contextMenuItems,
        }}
      >
        <ProjectPage project={project} projectId={project.id} />
      </ContextMenuContextConsumer.Provider>
    </ContextMenuContextProvider.Provider>
  );
}
function getGridLayout(total: number) {
  const COLS = 12;
  const ROWS = 12;
  const positions: { col: string; row: string }[] = [];

  if (total === 0) {
    return {
      templateColumns: `repeat(${COLS}, 1fr)`,
      templateRows: `repeat(${ROWS}, 1fr)`,
      positions,
    };
  }

  if (total === 1) {
    positions.push({ col: `1 / span ${COLS}`, row: `1 / span ${ROWS}` });
  } else if (total === 2) {
    const half = COLS / 2; // 6
    positions.push({ col: `1 / span ${half}`, row: `1 / span ${ROWS}` });
    positions.push({ col: `${half + 1} / span ${half}`, row: `1 / span ${ROWS}` });
  } else if (total === 3) {
    const third = COLS / 3; // 4
    for (let i = 0; i < 3; i++) {
      positions.push({ col: `${i * third + 1} / span ${third}`, row: `1 / span ${ROWS}` });
    }
  } else if (total === 4) {
    const half = COLS / 2; // 6
    const halfR = ROWS / 2; // 6
    for (let r = 0; r < 2; r++) {
      for (let c = 0; c < 2; c++) {
        positions.push({
          col: `${c * half + 1} / span ${half}`,
          row: `${r * halfR + 1} / span ${halfR}`,
        });
      }
    }
  } else if (total === 5) {
    // Top row: 3, bottom row: 2
    const third = COLS / 3; // 4
    const half = COLS / 2; // 6
    const halfR = ROWS / 2; // 6
    for (let i = 0; i < 3; i++) {
      positions.push({ col: `${i * third + 1} / span ${third}`, row: `1 / span ${halfR}` });
    }
    for (let i = 0; i < 2; i++) {
      positions.push({
        col: `${i * half + 1} / span ${half}`,
        row: `${halfR + 1} / span ${halfR}`,
      });
    }
  } else if (total === 6) {
    const third = COLS / 3; // 4
    const halfR = ROWS / 2; // 6
    for (let r = 0; r < 2; r++) {
      for (let c = 0; c < 3; c++) {
        positions.push({
          col: `${c * third + 1} / span ${third}`,
          row: `${r * halfR + 1} / span ${halfR}`,
        });
      }
    }
  } else {
    // Generic: up to 3 per row, distribute evenly
    const colsPerRow = Math.min(total, 3);
    const numRows = Math.ceil(total / colsPerRow);
    const rowSpan = Math.floor(ROWS / numRows);

    let idx = 0;
    for (let r = 0; r < numRows; r++) {
      const itemsInRow = r < numRows - 1 ? colsPerRow : total - idx;
      const colSpan = Math.floor(COLS / itemsInRow);
      for (let c = 0; c < itemsInRow; c++) {
        positions.push({
          col: `${c * colSpan + 1} / span ${colSpan}`,
          row: `${r * rowSpan + 1} / span ${rowSpan}`,
        });
        idx++;
      }
    }
  }

  return {
    templateColumns: `repeat(${COLS}, 1fr)`,
    templateRows: `repeat(${ROWS}, 1fr)`,
    positions,
  };
}
const EMPTY_REMOTES: never[] = [];

/** A grid tile; minimized ones are kept mounted (hidden) and shown as a chip in the dock. */
type GridItem = {
  key: string;
  node: ReactNode;
  minimized: boolean;
  title: string;
  connectionLabel?: string;
  /** Not connected yet: the chip connects instead of restoring. */
  pending?: boolean;
  restore: () => void;
  /** The mounted terminal, for its chip's actions (none while pending). */
  handle?: RefObject<MyTerminalHandle>;
};

function ProjectPage({ project, projectId }: { project: Project; projectId: number }) {
  const [projectFormOpen, setProjectFormOpen] = useState(false);
  const [scriptVisible, setScriptVisible] = useState(false);
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { mutate: patchProject, error } = usePatchProject(project.id, {
    onSuccess: () => {
      setProjectFormOpen(false);
    },
  });

  // Terminal views show the screen they mount with, so they must mount from a snapshot
  // taken now, not one cached by an earlier visit (or before a reconnect).
  const { data: terminals, isFetchedAfterMount: terminalsFresh } = useGetTerminals(project.id, {
    refetchOnMount: "always",
  });
  const { data: remotes, isPending: remotesPending } = useGetProjectRemotes(project.id);
  const { data: connections } = useGetConnections();
  const { data: statuses } = useConnectionStatuses();
  const remoteResults = useRemoteTerminals(remotes || EMPTY_REMOTES);
  const [connectionsOpen, setConnectionsOpen] = useState(false);

  useTerminalBroadcasts(pool.local, (terminalProjectId, update) => {
    updateCached<Terminal[]>(queryClient, getTerminalQueryKey(terminalProjectId), update);
  });
  const [trueAfterOneSecond, setTrueAfterOneSecond] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => {
      setTrueAfterOneSecond(true);
    }, 1000);
    return () => clearTimeout(timer);
  }, []);
  useEffect(() => {
    navigate(`/${project.slug}`, {
      replace: true,
    });
    // eslint-disable-next-line
  }, [project.slug]);

  useEffect(() => {
    document.title = (project.slug || "Untitled Project") + " | Super Terminal";
  }, [project.slug]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      // disable ctrl + F (terminals have their own search)
      if ((event.ctrlKey || event.metaKey) && event.code === "KeyF") return event.preventDefault();
      // disable browser command palette
      if ((event.ctrlKey || event.metaKey) && event.code === "KeyP" && event.shiftKey) {
        event.preventDefault();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
  const noop = useCallback(() => {}, []);
  // One ref per terminal, the same on every render.
  const handles = useRef(new Map<string, RefObject<MyTerminalHandle>>());
  const handleOf = (key: string) => {
    let handle = handles.current.get(key);
    if (!handle) handles.current.set(key, (handle = createRef<MyTerminalHandle>()));
    return handle;
  };

  // Lay out only once both lists are known, so the grid doesn't re-flow on start.
  let items: GridItem[] | null = null;
  if (terminalsFresh && !remotesPending) {
    const list: GridItem[] = [];
    (terminals || []).forEach((terminal) => {
      const key = `local:${terminal.id}`;
      list.push({
        key,
        handle: handleOf(key),
        minimized: !!terminal.minimized,
        title: terminal.title || "Terminal",
        restore: () => setTerminalMinimized(pool.local, project.id, terminal.id, false),
        node: (
          <MyTerminal
            ref={handleOf(key)}
            commandToExecute=""
            setCommandToExecute={noop}
            projectId={project.id}
            project={project}
            terminal={terminal}
            conn={pool.local}
          />
        ),
      });
    });
    remoteResults.forEach(({ remote, conn, data, fresh }) => {
      const connection = connections?.find((c) => c.id === remote.connectionId);
      const connectionLabel = connection?.name ?? `connection ${remote.connectionId}`;
      if (!data || !fresh) {
        // One tile per terminal it had last time, so the layout doesn't jump on connect.
        const cached = remote.cachedTerminals?.length ? remote.cachedTerminals : [null];
        cached.forEach((terminal) => {
          list.push({
            key: `remote:${remote.id}:${terminal?.id ?? "pending"}`,
            minimized: !!terminal?.minimized,
            title: terminal?.title || remote.remoteProjectSlug || "Terminal",
            connectionLabel,
            pending: true,
            restore: () => connectConnection(remote.connectionId).catch(reportError("Could not connect")),
            node: (
              <RemotePlaceholder
                remote={remote}
                connection={connection}
                status={statuses?.[remote.connectionId]}
                title={terminal?.title}
              />
            ),
          });
        });
        return;
      }
      data.terminals.forEach((terminal) => {
        // Generation in the key: after a reconnect the terminal remounts and restores its screen.
        const key = `${conn.id}:${terminal.id}:${data.generation}`;
        list.push({
          key,
          handle: handleOf(key),
          minimized: !!terminal.minimized,
          title: terminal.title || "Terminal",
          connectionLabel,
          restore: () => setTerminalMinimized(conn, data.remoteProjectId, terminal.id, false),
          node: (
            <MyTerminal
              ref={handleOf(key)}
              commandToExecute=""
              setCommandToExecute={noop}
              projectId={data.remoteProjectId}
              project={project}
              terminal={terminal}
              conn={conn}
              connectionLabel={connectionLabel}
            />
          ),
        });
      });
    });
    items = list;
  }
  const minimizedItems = (items || []).filter((item) => item.minimized);
  const layout = getGridLayout((items?.length ?? 0) - minimizedItems.length);
  let shown = 0;
  // Stable: the context menu re-adds its items whenever this changes, which re-renders
  // this page; a new function each render would loop.
  const minimizedRef = useRef(minimizedItems);
  minimizedRef.current = minimizedItems;
  const restoreAll = useCallback(
    () => minimizedRef.current.forEach((item) => !item.pending && item.restore()),
    [],
  );

  if (!projectId) return null;
  return (
    <>
      <ProjectForm
        onOpenChange={setProjectFormOpen}
        open={projectFormOpen}
        onProjectChange={(value: PostProjectRequest | PatchProjectRequest) => {
          patchProject(value);
        }}
        error={error}
        project={project}
      ></ProjectForm>
      {trueAfterOneSecond && (
        <Suspense>
          <ContextMenu
            project={project}
            setProjectFormOpen={setProjectFormOpen}
            setScriptVisible={setScriptVisible}
            setConnectionsOpen={setConnectionsOpen}
            remotes={remotes || EMPTY_REMOTES}
            minimizedCount={minimizedItems.length}
            restoreAll={restoreAll}
          />
        </Suspense>
      )}
      <ConnectionsDrawer open={connectionsOpen} onClose={() => setConnectionsOpen(false)} />
      {(remotes || EMPTY_REMOTES).map((remote) => (
        <RemoteBroadcasts key={remote.id} remote={remote} />
      ))}
      <Suspense>
        <ShellScriptComponent
          projectId={project.id}
          visible={scriptVisible}
          onVisibleChange={setScriptVisible}
        />
      </Suspense>

      {items && (
        <div className="terminal-page">
          <div
            className="terminal-grid"
            style={{ gridTemplateColumns: layout.templateColumns, gridTemplateRows: layout.templateRows }}
          >
            {items.map((item) => {
              const position = item.minimized ? undefined : layout.positions[shown++];
              return (
                <div
                  key={item.key}
                  style={
                    position
                      ? { display: "flex", minHeight: 0, gridColumn: position.col, gridRow: position.row }
                      : { display: "none" }
                  }
                >
                  {item.node}
                </div>
              );
            })}
            {minimizedItems.length > 0 && minimizedItems.length === items.length && (
              <div className="terminal-grid-empty">All terminals are minimized. Click one below to restore it.</div>
            )}
          </div>
          {minimizedItems.length > 0 && (
            <div className="terminal-dock">
              {minimizedItems.map((item) => (
                <div
                  key={item.key}
                  className={`terminal-dock-chip${item.pending ? " terminal-dock-chip--pending" : ""}`}
                  onContextMenu={() => item.handle?.current?.showMenu()}
                >
                  <button
                    className="terminal-dock-restore"
                    title={item.pending ? "Not connected yet: click to connect" : "Restore"}
                    onClick={item.restore}
                  >
                    {item.connectionLabel && <span className="terminal-connection-badge">{item.connectionLabel}</span>}
                    <span className="terminal-dock-title">{item.title}</span>
                  </button>
                  {item.handle && <TerminalActions minimized run={(command) => item.handle?.current?.run(command)} />}
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </>
  );
}

export default Project2;
