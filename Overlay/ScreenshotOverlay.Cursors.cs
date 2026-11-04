using System.Drawing;
using System.Windows.Forms;
using CloudShot.Overlay;

namespace CloudShot
{
	public partial class ScreenshotOverlay
	{
		private void SetOverlayCursor(OverlayCursorKind kind)
		{
			activeCursorKind = kind;
			if (isWaitCursor)
			{
				cursorWindow?.HideCursor();
				return;
			}

			if (!trackCursor || cursorWindow == null || cursorRenderer == null)
			{
				return;
			}

			Cursor hidden = cursorRenderer.HiddenCursor;
			if (hidden != null && (Cursor == null || Cursor.Handle != hidden.Handle))
			{
				Cursor = hidden;
			}

			if (!updatingCursorFromMouse)
			{
				UpdateInvertedCursor();
			}
		}

		private void UpdateInvertedCursor()
		{
			if (cursorWindow == null || cursorRenderer == null || isWaitCursor || !trackCursor || !isScreenshotValid || coordinateMapper == null)
			{
				cursorWindow?.HideCursor();
				return;
			}

			Bitmap frame = cursorRenderer.Render(activeCursorKind, lastMousePosition, screenshot, annotationLayer, coordinateMapper);
			if (frame == null)
			{
				cursorWindow.HideCursor();
				return;
			}

			cursorWindow.Present(frame, PointToScreen(lastMousePosition), cursorRenderer.GetHotspot(activeCursorKind));
		}

		private void SetWaitCursorActive(bool waiting)
		{
			isWaitCursor = waiting;
			if (waiting)
			{
				Cursor = Cursors.WaitCursor;
				cursorWindow?.HideCursor();
				return;
			}

			UpdateCursorForCurrentMode();
		}
	}
}
