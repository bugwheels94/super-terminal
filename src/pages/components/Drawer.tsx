import React, { useRef } from 'react';
import { createPortal } from 'react-dom';
import './Drawer.css';
import { FaTimes } from 'react-icons/fa';
interface NativeDialogProps {
	open: boolean;
	onClose: () => void;
	children: React.ReactNode;
	title: string;
	className?: string;
}

export const Drawer: React.FC<NativeDialogProps> = ({ open, onClose, children, title, className }) => {
	const dialogRef = useRef<HTMLDialogElement>(null);

	const handleClose = () => {
		if (dialogRef.current) {
			dialogRef.current.close();
		}
		onClose();
	};

	if (!open) return null;
	// In the body: a minimized terminal's own elements are hidden.
	return createPortal(
		<dialog ref={dialogRef} open={open} className={className ? `drawer ${className}` : 'drawer'}>
			<h4 className="dialog-title">{title}</h4>
			<button className="dialog-close" onClick={handleClose}>
				<FaTimes />
			</button>
			{children}
		</dialog>,
		document.body
	);
};

export default Drawer;
