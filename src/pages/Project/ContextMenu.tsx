import { useState, useRef, useContext, useEffect, useMemo, ReactNode, forwardRef } from 'react';
import { BsPlusLg, BsGear, BsTerminal, BsPlay, BsFolderX, BsFolder, BsHddNetwork, BsWindowStack } from 'react-icons/bs';
import { useNavigate } from 'react-router-dom';
import { confirmDialog } from '../../utils/dialog';
import { reportError } from '../../utils/notify';
import {
	useGetProjects,
	useGetRunningProjects,
	useDeleteProjectRunningStatus,
	Project,
	deleteProject,
} from '../../services/project';
import { usePostTerminal } from '../../services/terminals';
import { ProjectRemote, createRemoteTerminal, useGetConnections } from '../../services/connections';
import React from 'react';
import { ContextMenuContextConsumer, ContextMenuContextProvider, Coordinates, ItemType } from './Project';

type Position = { left: number; top: number } | null;

function ContextMenu({
	project,
	setMainCommandCounter,
	setProjectFormOpen,
	setScriptVisible,
	setConnectionsOpen,
	remotes,
	minimizedCount,
	restoreAll,
}: {
	project: Project;
	setMainCommandCounter: React.Dispatch<React.SetStateAction<number>>;
	setProjectFormOpen: React.Dispatch<React.SetStateAction<boolean>>;
	setScriptVisible: React.Dispatch<React.SetStateAction<boolean>>;
	setConnectionsOpen: React.Dispatch<React.SetStateAction<boolean>>;
	remotes: ProjectRemote[];
	/** Minimized terminals of this project, and a way to restore them all. */
	minimizedCount: number;
	restoreAll: () => void;
}) {
	const { data: connections } = useGetConnections();
	const navigate = useNavigate();
	const { data: projects } = useGetProjects();

	const reff = useRef<HTMLDivElement>(null);

	const contextMenuContextProvider = useContext(ContextMenuContextProvider);
	const contextMenuContextConsumer = useContext(ContextMenuContextConsumer);
	let iitems: ItemType[] = [];
	contextMenuContextConsumer.items.forEach((value) => {
		iitems.push(...value);
	});

	const { mutate: postTerminal } = usePostTerminal(project.id);
	const { data: runningProjects } = useGetRunningProjects();
	const { mutate: deleteProjectRunningStatus } = useDeleteProjectRunningStatus(project.id, {});
	const data = useMemo(
		() =>
			[
				{
					heading: `Project Actions(${project.slug || 'Untitled Project'})`,
					title: 'New Terminal',
					icon: <BsPlusLg style={{ verticalAlign: 'middle' }} />,
					onClick: () => postTerminal({}),
				},
				{
					title: 'New Remote Terminal',
					icon: <BsHddNetwork style={{ verticalAlign: 'middle' }} />,
					placeholder: 'No connections yet. Use "Manage Connections".',
					children: (connections || []).map((connection) => ({
						key: `connection-${connection.id}`,
						title: `${connection.name} (${connection.type.toUpperCase()})`,
						icon: <BsHddNetwork style={{ verticalAlign: 'middle' }} />,
						onClick: () => {
							createRemoteTerminal(
								project.id,
								connection.id,
								remotes.find((r) => r.connectionId === connection.id)
							).catch((e) => console.error('Failed to create remote terminal', e));
						},
					})),
					onClick: () => {},
				},
				{
					title: 'Manage Connections',
					icon: <BsHddNetwork style={{ verticalAlign: 'middle' }} />,
					onClick: () => setConnectionsOpen(true),
				},
				{
					title: 'Project Settings',
					icon: <BsGear style={{ verticalAlign: 'middle' }} />,
					onClick: () => {
						setProjectFormOpen(true);
					},
				},
				{
					title: 'Create Shell Script',
					icon: <BsTerminal style={{ verticalAlign: 'middle' }} />,
					onClick: () => {
						setScriptVisible(true);
					},
				},
				...(minimizedCount > 0
					? [
							{
								title: `Restore Minimized Terminals (${minimizedCount})`,
								icon: <BsWindowStack style={{ verticalAlign: 'middle' }} />,
								onClick: restoreAll,
							},
					  ]
					: []),
				{
					title: 'Run Main Command in all Terminals',
					icon: <BsPlay style={{ verticalAlign: 'middle' }} />,
					onClick: () => {
						setMainCommandCounter((s) => s + 1);
						setTimeout(() => {
							setMainCommandCounter(0);
						}, 0);
					},
				},

				...(project.slug !== ''
					? [
							{
								title: 'Close Project',
								icon: <BsFolderX style={{ verticalAlign: 'middle' }} />,
								onClick: () => {
									deleteProjectRunningStatus();
									navigate('/');
								},
							},

							{
								heading: 'Global Actions',
								title: <>Switch to Untitled Project</>,
								icon: <BsFolderX style={{ verticalAlign: 'middle' }} />,
								onClick: () => {
									navigate('/');
								},
							},
					  ]
					: [
							{
								heading: 'Global Actions',

								title: 'Save Untitled Project As',
								icon: <BsPlusLg style={{ verticalAlign: 'middle' }} />,
								onClick: () => {
									setProjectFormOpen(true);
								},
							},
					  ]),

				{
					title: `Manage Projects (${(runningProjects || []).length} running)`,
					icon: <BsFolder style={{ verticalAlign: 'middle' }} />,
					children: (projects || []).map((thisProject) => {
						return {
							title: `${thisProject.slug || 'Untitled Project'}${
								(runningProjects || []).includes(thisProject.id) ? ' (Running)' : ''
							}`,
							icon: <BsFolder style={{ verticalAlign: 'middle' }} />,
							child: (
								<ManageProject
									hideContextMenu={() => contextMenuContextProvider.setCoordinates(undefined)}
									project={thisProject}
									currentProjectId={project.id}
									runningProjects={runningProjects || []}
								/>
							),
						};
					}),
					onClick: () => {},
				},
			] as ItemType[],
		[
			project,
			runningProjects,
			projects,
			postTerminal,
			connections,
			remotes,
			setConnectionsOpen,
			deleteProjectRunningStatus,
			navigate,
			project.id,
			minimizedCount,
			restoreAll,
		]
	);

	const [contextMenuPosition, setContextMenuPosition] = useState<null | { left: number; top: number }>(null);

	useEffect(() => {
		if (!contextMenuContextConsumer.coordinates) {
			setContextMenuPosition(null);
			return;
		}

		if (contextMenuContextConsumer.items.get('parent')?.length === 0) return;
		const onContextMenu = function (e: Coordinates) {
			if (!reff.current) return;
			const { width, height } = getWindowDimensions();
			const { offsetWidth, offsetHeight } = reff.current;
			// Open towards where there's room; never past the window's top or left edge
			// (a menu taller than the space above the click used to open off screen).
			setContextMenuPosition({
				left: width - e.x > offsetWidth ? e.x : Math.max(0, e.x - offsetWidth),
				top: height - e.y > offsetHeight ? e.y : Math.max(0, e.y - offsetHeight),
			});
		};
		onContextMenu(contextMenuContextConsumer.coordinates);
		return () => {};
	}, [contextMenuContextConsumer.coordinates, contextMenuContextConsumer.items]);

	useEffect(() => {
		if (!contextMenuContextConsumer.coordinates) return;
		contextMenuContextProvider.addItems(data, 'parent');
	}, [contextMenuContextConsumer.coordinates, data]);

	useEffect(() => {
		const temp = (e: MouseEvent) => {
			e.preventDefault();
			contextMenuContextProvider.setCoordinates({ x: e.clientX, y: e.clientY });
			contextMenuContextProvider.removeAllItems();
		};
		function onContextMenuOut(e: MouseEvent) {
			if (reff.current?.contains(e.target as Node) || reff.current === e.target) return;
			contextMenuContextProvider.setCoordinates(undefined);
		}
		window.addEventListener('contextmenu', temp, true);
		window.addEventListener('click', onContextMenuOut);
		return () => {
			window.removeEventListener('click', onContextMenuOut);

			window.removeEventListener('contextmenu', temp, true);
		};
	}, []);
	const shouldContextMenuOpenLeftSide = useMemo(() => {
		if (!contextMenuPosition) return false;
		const window = getWindowDimensions();
		const box = reff.current?.getBoundingClientRect();
		if (!box) return false;
		return contextMenuPosition?.left > window.width - contextMenuPosition.left - box.width;
	}, [contextMenuPosition]);
	if (!projects?.length) return null;
	return (
		<>
			<ListItems
				key={contextMenuContextConsumer.id}
				ref={reff}
				tabIndex={1}
				items={iitems}
				position={contextMenuPosition}
				hideContextMenu={() => contextMenuContextProvider.setCoordinates(undefined)}
				shouldContextMenuOpenLeftSide={shouldContextMenuOpenLeftSide}
			/>
		</>
	);
}
function ManageProject({
	project,
	currentProjectId,
	hideContextMenu,
	runningProjects,
}: {
	runningProjects: number[];
	project: Project;
	currentProjectId: number;
	hideContextMenu: () => void;
}) {
	const { mutate: deleteProjectRunningStatus } = useDeleteProjectRunningStatus(project.id, {
		onSuccess: () => {},
	});
	const navigate = useNavigate();
	//* reloading cause the context menu is not behaving */
	return (
		<>
			{currentProjectId !== project.id && (
				<div
					className="list-item"
					onClick={() => {
						navigate(`/${project.slug}`);
						hideContextMenu();
					}}
				>
					Open
				</div>
			)}
			{runningProjects.includes(project.id) && (
				<div className="list-item" onClick={() => deleteProjectRunningStatus()}>
					Terminate all Running Terminals
				</div>
			)}
			{project.slug && (
				<div
					className="list-item"
					onClick={async () => {
						hideContextMenu();
						const ok = await confirmDialog(
							`Delete the project "${project.slug}"? Its terminals are closed and their screens deleted.`,
							{ confirmLabel: 'Delete', danger: true },
						);
						if (!ok) return;
						deleteProject(project.id).catch(reportError('Could not delete the project'));
						// Don't stay on (and so recreate) the deleted project.
						if (currentProjectId === project.id) navigate('/');
					}}
				>
					Delete
				</div>
			)}
		</>
	);
}
const getWindowDimensions = () => {
	const width = window.innerWidth || document.documentElement.clientWidth || document.body.clientWidth;
	const height = window.innerHeight || document.documentElement.clientHeight || document.body.clientHeight;
	return { width, height };
};
const ListItems = forwardRef<
	HTMLDivElement,
	{
		tabIndex?: number;
		position: Position | null;
		hideContextMenu: () => void;
		items?: ItemType[];
		placeholder?: string;
		child?: ReactNode;
		shouldContextMenuOpenLeftSide: boolean;
	}
>(({ tabIndex, items, placeholder, position, child, hideContextMenu, shouldContextMenuOpenLeftSide }, ref) => {
	const [childrenPosition, setChildrenPosition] = useState<Position & { itemId: string }>({
		left: -10000,
		top: 0,
		itemId: '',
	});

	return (
		<div tabIndex={tabIndex} ref={ref} className="list-items" style={position ? position : { left: '-5000px' }}>
			{items?.length ? (
				items.map((item) => {
					return (
						<React.Fragment key={item.key || item.title}>
							{item.heading && (
								<div className="list-item-heading">
									<strong>{item.heading}</strong>
								</div>
							)}
							<ListItem
								shouldContextMenuOpenLeftSide={shouldContextMenuOpenLeftSide}
								hideContextMenu={hideContextMenu}
								item={item}
								childrenPosition={childrenPosition}
								setChildrenPosition={setChildrenPosition}
							/>
						</React.Fragment>
					);
				})
			) : child ? (
				child
			) : (
				<em>{placeholder}</em>
			)}
		</div>
	);
});
const ListItem = ({
	item,
	childrenPosition,
	setChildrenPosition,
	hideContextMenu,
	shouldContextMenuOpenLeftSide,
}: {
	item: ItemType;
	shouldContextMenuOpenLeftSide: boolean;
	childrenPosition: any;
	setChildrenPosition: any;
	hideContextMenu: () => void;
}) => {
	const ref = useRef<HTMLDivElement>(null);
	const ref2 = useRef<HTMLDivElement>(null);
	return (
		<>
			<div
				className="list-item"
				onBlur={() => {
					setChildrenPosition({ left: -10000, top: 0 });
				}}
				onClick={
					item.children || item.child
						? () => {
								if (!ref.current) return;
								const rect = ref.current.getBoundingClientRect();
								if (!ref2.current) return;
								const newRect = ref2.current.getBoundingClientRect();

								if (!shouldContextMenuOpenLeftSide) {
									setChildrenPosition({
										left: rect.width + 6,
										bottom: 0,
										id: item.title,
									});
								} else {
									setChildrenPosition({
										left: 0 - newRect.width - 6,
										bottom: 0,
										id: item.title,
									});
								}
						  }
						: () => {
								item.onClick();
								ref.current?.blur();
								hideContextMenu();
						  }
				}
				ref={ref}
			>
				{item.icon}
				<span style={{ fontSize: '1.3rem', paddingLeft: '1rem' }}>{item.title}</span>
				{item.children || item.child ? (
					<ListItems
						tabIndex={undefined}
						shouldContextMenuOpenLeftSide={shouldContextMenuOpenLeftSide}
						ref={ref2}
						placeholder={item.placeholder}
						items={item.children}
						child={item.child}
						hideContextMenu={hideContextMenu}
						position={
							childrenPosition.id === item.title
								? childrenPosition
								: {
										left: -10000,
										top: 0,
								  }
						}
					/>
				) : null}
			</div>
		</>
	);
};
export default ContextMenu;
