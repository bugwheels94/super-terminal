import { useMutation } from '@tanstack/react-query';
import { ApiError } from '../utils/error';
import { fetchSocket } from '../utils/fetch';

/** Forget what the project's terminals show, their saved screens included. */
export const useClearProjectScreens = (projectId: number) => {
	return useMutation<unknown, ApiError>({
		mutationFn: () =>
			fetchSocket(`delete:project-screens`, {
				data: { projectId },
				namespace: 'project',
				forget: true,
			}),
	});
};
