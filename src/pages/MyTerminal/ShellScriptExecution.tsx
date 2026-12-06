import { ShellScript, usePostProjectScriptExecution } from '../../services/shellScript';
import { FaPlay } from 'react-icons/fa';
import { useMemo, useState } from 'react';
import { Connection } from '../../utils/connection';
import '../components/form.css';

/** Replace every `{{name}}` placeholder with its value. */
function renderScript(script: string, values: Record<string, unknown>) {
	let result = script;
	Object.keys(values).forEach((key) => {
		result = result.split(`{{${key}}}`).join(String(values[key] ?? ''));
	});
	return result;
}

function initialValues(script: ShellScript) {
	const values: Record<string, string> = {};
	script.parameters.forEach((parameter) => {
		values[parameter.name] = parameter.type === 'pre-defined' ? parameter.possibleValues[0] ?? '' : '';
	});
	return values;
}

export const ShellScriptExecution = ({
	terminalId,
	script,
	onClose,
	conn,
}: {
	script: ShellScript;
	terminalId: number;
	onClose: (v: boolean) => void;
	conn: Connection;
}) => {
	const { mutateAsync } = usePostProjectScriptExecution(terminalId, script.id);
	const [values, setValues] = useState<Record<string, string>>(() => initialValues(script));

	// Unfilled parameters stay visible as {{name}} in the preview.
	const preview = useMemo(() => {
		const filled = Object.fromEntries(Object.entries(values).filter(([, v]) => v !== ''));
		return renderScript(script.script, filled);
	}, [values, script.script]);

	return (
		<form
			className="form"
			style={{ padding: '0 1.5rem 1.5rem' }}
			onSubmit={(e) => {
				e.preventDefault();
				if (conn.isLocal) {
					mutateAsync(values);
				} else {
					// Scripts are stored locally; a remote terminal just receives the rendered text.
					conn.fetch('post:terminal-command', {
						namespace: 'terminal',
						forget: true,
						data: { terminalId, command: renderScript(script.script, values) + '\n' },
					});
				}
				onClose(false);
			}}
		>
			{script.parameters.map((parameter, index) => (
				<label className="form-row" key={parameter.name}>
					<span className="form-label">{parameter.name}</span>
					{parameter.type === 'manual' ? (
						<input
							className="form-input"
							autoFocus={index === 0}
							value={values[parameter.name] ?? ''}
							onChange={(e) => setValues((v) => ({ ...v, [parameter.name]: e.target.value }))}
						/>
					) : (
						<select
							className="form-select"
							autoFocus={index === 0}
							value={values[parameter.name] ?? ''}
							onChange={(e) => setValues((v) => ({ ...v, [parameter.name]: e.target.value }))}
						>
							{parameter.possibleValues.map((value) => (
								<option key={value} value={value}>
									{value}
								</option>
							))}
						</select>
					)}
				</label>
			))}
			<strong>Preview Script:</strong>
			<div className="script-preview">{preview}</div>
			<div className="form-actions">
				<button type="submit" className="btn btn-primary">
					<FaPlay />
					Execute
				</button>
			</div>
		</form>
	);
};
