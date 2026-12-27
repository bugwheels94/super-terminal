import { UseMutationOptions, useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type { ITheme } from "ghostty-web";
import { fetchSocket } from "../utils/fetch";
import { useMutationPlus } from "../utils/reactQueryPlus/mutation";
import { useQueryPlus } from "../utils/reactQueryPlus/query";
import { ApiError } from "../utils/error";
import { cacheKey, setCached, updateCached } from "../utils/reactQueryPlus/cache";
import { appendUnique, byId, removeWhere, replaceWhere } from "../utils/lists";
import { pool, ServerMessage } from "../utils/connection";

export type Project = {
  slug: string;
  id: number;
  terminalTheme?: ITheme;
  fontSize?: number;
  terminalLayout: "automatic" | "manual";
  scrollback?: number;
  maxLogSizeMb?: number | null;
};

export type PostProjectRequest = Omit<Project, "id">;
export type PatchProjectRequest = Partial<Project>;
export const getProjectQueryKey = (id: number) => `/projects/${id}`;
export const getProjectsQueryKey = () => `/projects`;
export const runningProjectsQueryKey = "/running-projects";

export const usePatchProject = (
  projectId: number,
  options: UseMutationOptions<Project, ApiError, PatchProjectRequest> = {},
) => {
  return useMutationPlus<Project, PatchProjectRequest>(
    getProjectQueryKey(projectId),
    (body) =>
      fetchSocket<Project>(`patch:project`, {
        data: { project: body as any, id: projectId },
        namespace: "project",
      }),
    options,
  );
};

export const useGetProjects = () => {
  return useQueryPlus(
    getProjectsQueryKey(),
    () =>
      fetchSocket<Project[]>(`get:projects`, {
        namespace: "project",
      }),
    {
      refetchOnMount: true,
    },
  );
};
export const usePutProject = (projectSlug: string) => {
  return useQueryPlus<number>(
    `/projects/${projectSlug}`,
    () =>
      fetchSocket<number>(`put:project`, {
        data: projectSlug,
        namespace: "project",
      }),
    {
      placeholderData: (prev: any) => prev,
    },
  );
};
export const useGetProject = (id?: number) => {
  return useQueryPlus(
    getProjectQueryKey(id || -1),
    () =>
      fetchSocket<Project>(`get:project`, {
        namespace: "project",
        data: id,
      }),
    { enabled: id !== undefined, placeholderData: (prev: any) => prev },
  );
};

/** Not a mutation hook: it's started from a context menu that unmounts right away. */
export const deleteProject = (id: number) => fetchSocket(`delete:project`, { namespace: "project", data: id });
export const useGetRunningProjects = () => {
  return useQueryPlus(
    runningProjectsQueryKey,
    () =>
      fetchSocket<number[]>(`get:running-projects`, {
        namespace: "project",
      }),
    {
      initialData: [],
    },
  );
};
export const useDeleteProjectRunningStatus = (
  projectId: number,
  options: UseMutationOptions<Project, ApiError>,
) => {
  return useMutation({
    mutationFn: () =>
      fetchSocket<Project>(`close:running-projects`, {
        data: projectId,
        namespace: "project",
      }),
    ...options,
  });
};

/** Keeps project caches in sync with the local server's broadcasts. Mount once. */
export function useProjectBroadcasts() {
  const queryClient = useQueryClient();
  useEffect(() => {
    const listener = ({ detail: message }: CustomEvent<ServerMessage>) => {
      switch (message.name) {
        case "response|post:running-projects":
          updateCached<number[]>(queryClient, runningProjectsQueryKey, (ids) => appendUnique(ids, Number(message.data)));
          break;
        case "response|close:running-projects":
          updateCached<number[]>(queryClient, runningProjectsQueryKey, (ids) =>
            removeWhere(ids, (id) => id === Number(message.data)),
          );
          break;
        case "response|patch:project": {
          const project = message.data as Project;
          setCached(queryClient, getProjectQueryKey(project.id), project);
          updateCached<Project[]>(queryClient, getProjectsQueryKey(), (projects) =>
            replaceWhere(projects, byId(project.id), () => project),
          );
          break;
        }
        case "response|post:projects": {
          const project = message.data as Project;
          updateCached<Project[]>(queryClient, getProjectsQueryKey(), (projects) =>
            appendUnique(projects, project, (a, b) => a.id === b.id),
          );
          break;
        }
        case "response|delete:project": {
          const id = Number(message.data);
          const slug = queryClient.getQueryData<Project[]>(cacheKey(getProjectsQueryKey()))?.find(byId(id))?.slug;
          updateCached<Project[]>(queryClient, getProjectsQueryKey(), (projects) => removeWhere(projects, byId(id)));
          // Opening the name again creates a new project; don't start from the old id.
          queryClient.removeQueries({ queryKey: cacheKey(getProjectQueryKey(id)) });
          if (slug !== undefined) queryClient.removeQueries({ queryKey: cacheKey(`/projects/${slug}`) });
          break;
        }
      }
    };
    pool.local.addEventListener("message", listener);
    return () => pool.local.removeEventListener("message", listener);
  }, [queryClient]);
}
