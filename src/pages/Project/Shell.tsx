import { useMemo, useState } from 'react';
import { confirmDialog } from '../../utils/dialog';
import { FaTimes } from 'react-icons/fa';
import { useGetProjects } from '../../services/project';
import {
	ShellScript,
	useCloneProjectScript,
	useDeleteProjectScript,
	usePatchProjectScript,
} from '../../services/shellScript';
import '../components/form.css';

type Parameter = ShellScript['parameters'][number];

const NAME_PATTERN = /^[A-Za-z0-9-_.]+$/;
const PARAMETER_PATTERN = /^[A-Za-z0-9-_]+$/;

/**
 * Parameters for the `{{name}}` placeholders in a script, in order of appearance.
 * Parameters that already exist keep their type and allowed values.
 */
function parametersFromScript(script: string, existing: Parameter[]): Parameter[] {
	const names = [...new Set([...script.matchAll(/\{\{([A-Za-z0-9-_]+)\}\}/g)].map((m) => m[1]))];
	return names.map(
		(name) => existing.find((p) => p.name === name) ?? { name, type: 'manual', possibleValues: [] },
	);
}

export const Shell = ({ shellScript, projectId }: { shellScript: ShellScript; projectId: number }) => {
	const { mutateAsync: patchProjectScript } = usePatchProjectScript(projectId, shellScript.id);
	const { mutateAsync: deleteProjectScript } = useDeleteProjectScript(projectId, shellScript.id);
	const { mutateAsync: cloneProjectScript } = useCloneProjectScript(projectId, shellScript.id);
	const { data: projects } = useGetProjects();

	const [name, setName] = useState(shellScript.name ?? '');
	const [script, setScript] = useState(shellScript.script ?? '');
	const [scriptProjectId, setScriptProjectId] = useState<number>(shellScript.projectId || 0);
	const [parameters, setParameters] = useState<Parameter[]>(shellScript.parameters ?? []);
	// Show validation errors only after the first save attempt.
	const [submitted, setSubmitted] = useState(false);

	const projectOptions = useMemo(() => {
		const options = (projects || [])
			.filter((project) => project.slug)
			.map((project) => ({ value: project.id, label: project.slug }));
		return [{ value: 0, label: 'Shared among All Projects' }, ...options];
	}, [projects]);

	const errors = {
		name: NAME_PATTERN.test(name) ? null : 'Name can only contain alphabets, numbers, -, _ and .',
		script: script.trim() ? null : 'Script is required',
		parameters: parameters.map((p) =>
			PARAMETER_PATTERN.test(p.name) ? null : 'Parameter Name can only contain alphabets, numbers, -, _',
		),
	};
	const hasErrors = !!errors.name || !!errors.script || errors.parameters.some(Boolean);

	const updateParameter = (index: number, change: Partial<Parameter>) =>
		setParameters((list) => list.map((p, i) => (i === index ? { ...p, ...change } : p)));

	return (
		<form
			className="form"
			onSubmit={(e) => {
				e.preventDefault();
				setSubmitted(true);
				if (hasErrors) return;
				patchProjectScript({
					name,
					script,
					projectId: scriptProjectId || null,
					parameters: parameters.map((p) => ({
						...p,
						possibleValues: p.possibleValues.filter((v) => v.trim() !== ''),
					})),
				});
			}}
		>
			<label className="form-row">
				<span className="form-label">Name</span>
				<span className="form-field">
					<input
						className={`form-input${submitted && errors.name ? ' invalid' : ''}`}
						value={name}
						onChange={(e) => setName(e.target.value)}
					/>
					{submitted && errors.name && <span className="form-error">{errors.name}</span>}
				</span>
			</label>

			<label className="form-row">
				<span className="form-label">Script</span>
				<span className="form-field">
					<textarea
						className={`form-textarea${submitted && errors.script ? ' invalid' : ''}`}
						placeholder={'any script in your default shell\necho {{parameter_name}}'}
						value={script}
						onChange={(e) => {
							setScript(e.target.value);
							setParameters((existing) => parametersFromScript(e.target.value, existing));
						}}
					/>
					{submitted && errors.script && <span className="form-error">{errors.script}</span>}
				</span>
			</label>

			<label className="form-row">
				<span className="form-label">Belongs to Project</span>
				<select
					className="form-select"
					value={scriptProjectId}
					onChange={(e) => setScriptProjectId(Number(e.target.value))}
				>
					{projectOptions.map((option) => (
						<option key={option.value} value={option.value}>
							{option.label}
						</option>
					))}
				</select>
			</label>

			<div className="form-row">
				<span className="form-label">Parameters</span>
				<div className="form-field">
					{parameters.length === 0 && (
						<span className="form-muted">Use {'{{name}}'} in the script to add a parameter.</span>
					)}
					{parameters.map((parameter, index) => (
						<div className="form-group" key={index}>
							<label className="form-row">
								<span className="form-label">Name</span>
								<span className="form-field">
									<input
										className={`form-input${submitted && errors.parameters[index] ? ' invalid' : ''}`}
										value={parameter.name}
										onChange={(e) => updateParameter(index, { name: e.target.value })}
									/>
									{submitted && errors.parameters[index] && (
										<span className="form-error">{errors.parameters[index]}</span>
									)}
								</span>
							</label>
							<label className="form-row">
								<span className="form-label">Type</span>
								<select
									className="form-select"
									value={parameter.type}
									onChange={(e) => updateParameter(index, { type: e.target.value as Parameter['type'] })}
								>
									<option value="manual">Enter Manually when executing Script</option>
									<option value="pre-defined">Choose from Pre-defined list when executing Script</option>
								</select>
							</label>
							<div className="form-row">
								<span className="form-label">Allowed Values</span>
								<div className="form-field">
									{parameter.possibleValues.map((value, valueIndex) => (
										<div className="form-inline" key={valueIndex}>
											<input
												className="form-input"
												placeholder="Possible Value for the parameter"
												value={value}
												onChange={(e) =>
													updateParameter(index, {
														possibleValues: parameter.possibleValues.map((v, i) =>
															i === valueIndex ? e.target.value : v,
														),
													})
												}
											/>
											<button
												type="button"
												className="btn btn-danger btn-icon"
												title="Remove"
												onClick={() =>
													updateParameter(index, {
														possibleValues: parameter.possibleValues.filter((_, i) => i !== valueIndex),
													})
												}
											>
												<FaTimes />
											</button>
										</div>
									))}
									<button
										type="button"
										className="btn btn-dashed"
										onClick={() => updateParameter(index, { possibleValues: [...parameter.possibleValues, ''] })}
									>
										+ Add to Allowed Values
									</button>
								</div>
							</div>
						</div>
					))}
				</div>
			</div>

			<hr className="form-divider" />
			<div className="form-actions">
				<button type="submit" className="btn btn-primary">
					Save
				</button>
				<button
					type="button"
					className="btn btn-danger"
					onClick={async () => {
						if (await confirmDialog(`Delete the script "${shellScript.name}"?`, { confirmLabel: 'Delete', danger: true }))
							deleteProjectScript();
					}}
				>
					Delete
				</button>
				<button type="button" className="btn" onClick={() => cloneProjectScript(shellScript)}>
					Clone
				</button>
			</div>
		</form>
	);
};

