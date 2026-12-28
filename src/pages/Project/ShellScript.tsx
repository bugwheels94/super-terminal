import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  getProjectScriptQueryKey,
  ShellScript,
  useGetProjectScripts,
  usePostProjectScript,
} from "../../services/shellScript";
import { ws } from "../../utils/socket";
import type { ServerMessage } from "../../utils/connection";
import { Shell } from "./Shell";
import Drawer from "../components/Drawer";
import { updateCached } from "../../utils/reactQueryPlus/cache";
import { appendUnique, byId, removeWhere, replaceWhere } from "../../utils/lists";

const ShellScriptComponent = ({
  projectId,
  visible,
  onVisibleChange,
}: {
  projectId: number;
  visible: boolean;
  onVisibleChange: (_: boolean) => void;
}) => {
  const { data } = useGetProjectScripts(projectId);
  const { mutateAsync: postScript } = usePostProjectScript(projectId);
  const queryClient = useQueryClient();
  const [expandedId, setExpandedId] = useState<number | null>(null);

  useEffect(() => {
    function listener({ detail: message }: CustomEvent<ServerMessage>) {
      if (!message.name || !message.name.startsWith("response|")) return;
      const name = message.name.replace(/^response\|/, "");
      if (!name.endsWith(":script") || !message.data) return;

      const pid = Number(message.data.projectId);
      const key = getProjectScriptQueryKey(pid);
      const script = message.data.data as ShellScript;
      const scriptId = Number(message.data.scriptId);
      switch (name) {
        case "post:script":
        case "clone:script":
          updateCached<ShellScript[]>(queryClient, key, (scripts) =>
            appendUnique(scripts, script, (a, b) => a.id === b.id),
          );
          break;
        case "patch:script":
          updateCached<ShellScript[]>(queryClient, key, (scripts) => replaceWhere(scripts, byId(scriptId), () => script));
          break;
        case "delete:script":
          updateCached<ShellScript[]>(queryClient, key, (scripts) => removeWhere(scripts, byId(scriptId)));
          break;
      }
    }
    ws.addEventListener("message", listener);
    return () => {
      ws.removeEventListener("message", listener);
    };
  }, [queryClient]);

  return (
    <Drawer
      title="Executable Scripts"
      onClose={() => {
        onVisibleChange(false);
      }}
      open={visible}
    >
      <div style={{ padding: "1rem" }}>
        <button
          style={{
            padding: "7px 16px",
            fontSize: "13px",
            cursor: "pointer",
            background: "#fff",
            border: "1px solid #ccc",
            borderRadius: "4px",
            marginBottom: "1rem",
          }}
          onClick={() => postScript({ name: "Untitled Script" })}
        >
          + New Script
        </button>
        <div style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
          {data?.map((shellScript) => (
            <div key={shellScript.id} style={{ border: "1px solid #ddd", borderRadius: "4px" }}>
              <div
                style={{
                  padding: "8px 12px",
                  cursor: "pointer",
                  background: expandedId === shellScript.id ? "#f0f0f0" : "#fafafa",
                  borderRadius: "4px",
                  fontSize: "13px",
                  userSelect: "none",
                }}
                onClick={() => setExpandedId(expandedId === shellScript.id ? null : shellScript.id)}
              >
                {expandedId === shellScript.id ? "▾" : "▸"} {shellScript.name}
              </div>
              {expandedId === shellScript.id && (
                <div style={{ padding: "8px 12px", borderTop: "1px solid #eee" }}>
                  <Shell shellScript={shellScript} projectId={projectId} />
                </div>
              )}
            </div>
          ))}
        </div>
      </div>
    </Drawer>
  );
};
export default ShellScriptComponent;
