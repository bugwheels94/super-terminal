import { fetchSocket } from '../utils/fetch';
import { useMutationPlus } from '../utils/reactQueryPlus/mutation';

/** Forget what the project's terminals show, their saved screens included. */
export const useClearProjectScreens = (projectId: number) => {
	return useMutationPlus<unknown>(`/project-screens/${projectId}`, () =>
		fetchSocket(`delete:project-screens`, {
			data: { projectId },
			namespace: 'project',
			forget: true,
		})
	);
};
