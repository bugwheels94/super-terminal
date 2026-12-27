import './App.css';
import 'xterm/css/xterm.css';
import { Routes, Route, useNavigate, useParams } from 'react-router-dom';
// const Project = React.lazy(() => import('./pages/Project/Project'));
import Project from './pages/Project/Project';
import { useCallback, useEffect, useState } from 'react';
import { ws } from './utils/socket';
import ConnectionLoginModal from './pages/Connections/ConnectionLoginModal';
import { useProjectBroadcasts } from './services/project';
import { BusEvent, useBusEvent } from './services/bus';
function ProjectRoute({ wsKey }: { wsKey: number }) {
	const { projectSlug } = useParams<'projectSlug'>();
	return <Project key={`${wsKey}-${projectSlug}`} />;
}

function App() {
	const [key, setKey] = useState(0);
	useProjectBroadcasts();
	// `ui/open` on the bus (e.g. from the Hammerspoon overlay): the focused window opens
	// that project. Only the focused one, so other windows keep their projects.
	const navigate = useNavigate();
	const onOpenProject = useCallback(
		(event: BusEvent) => {
			const slug = event.data?.project;
			if (typeof slug === 'string' && slug && document.hasFocus()) navigate(`/${encodeURIComponent(slug)}`);
		},
		[navigate]
	);
	useBusEvent('ui/open', onOpenProject);
	// A file dropped outside a terminal would make the page navigate to it.
	useEffect(() => {
		const ignore = (e: DragEvent) => {
			if (e.dataTransfer?.types.includes('Files')) e.preventDefault();
		};
		window.addEventListener('dragover', ignore);
		window.addEventListener('drop', ignore);
		return () => {
			window.removeEventListener('dragover', ignore);
			window.removeEventListener('drop', ignore);
		};
	}, []);
	// After the local server connection comes back, remount the project so it rejoins its
	// broadcast group, reloads terminals (respawned if the server restarted) and replays logs.
	useEffect(() => {
		let firstOpen = true;
		const onOpen = () => {
			if (!firstOpen) setKey((k) => k + 1);
			firstOpen = false;
		};
		ws.addEventListener('open', onOpen);
		return () => ws.removeEventListener('open', onOpen);
	}, []);
	return (
		<>
			<ConnectionLoginModal />
			<Routes>
				<Route path="/:projectSlug?" element={<ProjectRoute wsKey={key} />} />
			</Routes>
		</>
	);
}

export default App;
