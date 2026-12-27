// The point of a comment, for the review page and for what the assistant reads. A comment on an element holds the frame that the element
// had when the user clicked on it, and the point goes with the element: it has the same place in the frame that the element has now. Any
// other point, and that of an element which is gone, stays where the user clicked.
export function pointNow({ point, element_frame: frame }, element) {
	if (!point || !frame || !element || ['x', 'y', 'width', 'height'].every(side => frame[side] === element[side])) return point ?? null;
	const along = (value, start, length, now, size) => Math.round((now + size * (length > 0 ? Math.min(1, Math.max(0, (value - start) / length)) : 0.5)) * 10) / 10;
	return { x: along(point.x, frame.x, frame.width, element.x, element.width), y: along(point.y, frame.y, frame.height, element.y, element.height) };
}
