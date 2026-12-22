// Draws the screen-wide center alignment guides while dragging Quick Calculator.
import "./style.css";

const vertical = document.getElementById("guide-v") as unknown as SVGLineElement | null;
const horizontal = document.getElementById("guide-h") as unknown as SVGLineElement | null;

function applyLine(line: SVGLineElement | null, snapped: boolean, color: string) {
  if (!line) return;
  line.setAttribute("stroke", color);
  line.setAttribute("stroke-opacity", snapped ? "0.9" : "0.35");
  line.setAttribute("stroke-width", snapped ? "1.5" : "1");
  if (snapped) line.removeAttribute("stroke-dasharray");
  else line.setAttribute("stroke-dasharray", "6 5");
}

function setGuides(snappedX: boolean, snappedY: boolean, color = "#99ceff") {
  applyLine(vertical, snappedX, color);
  applyLine(horizontal, snappedY, color);
}

(window as unknown as { __setGuides?: typeof setGuides }).__setGuides = setGuides;
setGuides(false, false);
