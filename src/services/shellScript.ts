import { useMutation } from '@tanstack/react-query';
import { ApiError } from '../utils/error';
import { fetchSocket } from '../utils/fetch';
import { useCachedQuery } from '../utils/query';
import { addPrefixIfNotEmpty } from '../utils/string';

export type ShellScript = {
	id: number;
	script: string;
	name: string;
	parameters: {
		name: string;
		type: 'manual' | 'pre-defined';
		possibleValues: string[];
	}[];
	projectId: number | null;
};
type PostShellScript = Partial<Omit<ShellScript, 'id'>>;
type PatchShellScript = Partial<PostShellScript>;

export const getProjectScriptQueryKey = (projectId: number, scriptId?: number) =>
	`/projects/${projectId}/${addPrefixIfNotEmpty(scriptId, 'scripts/')}`;

export const usePatchProjectScript = (projectId: number, scriptId: number) => {
	return useMutation<null, ApiError, PatchShellScript>({
		mutationFn: (body) =>
			fetchSocket(`patch:script`, {
				namespace: 'shell-script',
				forget: true,
				data: {
					scriptId,
					projectId,
					script: body,
				},
			}),
	});
};
export const useGetProjectScripts = (projectId: number) => {
	return useCachedQuery(
		getProjectScriptQueryKey(projectId),
		async () => {
			try {
				const d = fetchSocket<ShellScript[]>(`get:scripts`, {
					namespace: 'shell-script',
					data: projectId,
				});
				return d;
			} catch (e) {
				console.log(e);
			}
		},
		{
			refetchOnMount: true,
		}
	);
};
export const usePostProjectScript = (projectId: number) => {
	return useMutation<null, ApiError, PostShellScript>({
		mutationFn: (body) =>
			fetchSocket(`post:script`, {
				namespace: 'shell-script',
				forget: true,
				data: {
					projectId,
					...body,
				},
			}),
	});
};
export const useCloneProjectScript = (projectId: number, scriptId: number) => {
	return useMutation<null, ApiError, PostShellScript>({
		mutationFn: () =>
			fetchSocket(`clone:script`, {
				namespace: 'shell-script',
				forget: true,
				data: {
					scriptId: scriptId,
					projectId,
				},
			}),
	});
};
export const usePostProjectScriptExecution = (terminalId: number, scriptId: number) => {
	return useMutation<null, ApiError, Record<string, unknown>>({
		mutationFn: (body) =>
			fetchSocket(`execute:script`, {
				namespace: 'shell-script',
				data: {
					scriptId,
					terminalId,
					parameters: body,
				},
			}),
	});
};

export const useDeleteProjectScript = (projectId: number, scriptId: number) => {
	return useMutation<unknown, ApiError>({
		mutationFn: () =>
			fetchSocket(`delete:script`, {
				namespace: 'shell-script',
				forget: true,
				data: { scriptId, projectId },
			}),
	});
};
