using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace CloudShot
{
	public sealed class CaptureViewer : Form
	{
		private const int BarHeight = 36;
		private const int WmNcLButtonDown = 0xA1;
		private const int HtCaption = 0x2;

		private static readonly List<CaptureViewer> OpenViewers = new List<CaptureViewer>();

		private readonly ImageCanvas canvas;
		private readonly CheckBox alwaysOnTopCheckBox;
		private Bitmap image;

		public CaptureViewer(Bitmap image)
		{
			this.image = image ?? throw new ArgumentNullException(nameof(image));

			Text = "Pinned capture";
			FormBorderStyle = FormBorderStyle.Sizable;
			StartPosition = FormStartPosition.CenterScreen;
			ShowInTaskbar = true;
			MinimizeBox = true;
			MaximizeBox = true;
			KeyPreview = true;
			BackColor = Color.FromArgb(24, 24, 24);
			MinimumSize = new Size(320, 220);

			try
			{
				string iconPath = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "app.ico");
				if (File.Exists(iconPath))
				{
					Icon = new Icon(iconPath);
				}
			}
			catch
			{
			}

			alwaysOnTopCheckBox = new CheckBox
			{
				Text = "Always on top",
				ForeColor = Color.White,
				BackColor = Color.FromArgb(32, 32, 32),
				Font = new Font("Segoe UI", 9f),
				AutoSize = true,
				Checked = true,
				Location = new Point(12, 8)
			};
			alwaysOnTopCheckBox.CheckedChanged += (sender, args) => ApplyAlwaysOnTop();

			Panel bar = new Panel
			{
				Dock = DockStyle.Top,
				Height = BarHeight,
				BackColor = Color.FromArgb(32, 32, 32)
			};
			bar.Controls.Add(alwaysOnTopCheckBox);

			canvas = new ImageCanvas();
			canvas.Dock = DockStyle.Fill;
			canvas.Image = image;
			canvas.MouseDown += BeginWindowDrag;
			bar.MouseDown += BeginWindowDrag;

			Controls.Add(canvas);
			Controls.Add(bar);

			ApplyInitialSize();
			TopMost = true;
			KeyDown += CaptureViewer_KeyDown;
		}

		public static void Open(Bitmap image)
		{
			CaptureViewer viewer = new CaptureViewer(image);
			viewer.Show();
		}

		public static void SetCaptureInProgress(bool inProgress)
		{
			foreach (CaptureViewer viewer in OpenViewers.ToArray())
			{
				if (viewer.IsDisposed)
				{
					continue;
				}

				viewer.TopMost = !inProgress && viewer.alwaysOnTopCheckBox.Checked;
			}
		}

		protected override void OnShown(EventArgs e)
		{
			base.OnShown(e);
			if (!OpenViewers.Contains(this))
			{
				OpenViewers.Add(this);
			}

			ApplyAlwaysOnTop();
		}

		protected override void OnFormClosed(FormClosedEventArgs e)
		{
			OpenViewers.Remove(this);
			canvas.Image = null;
			Bitmap held = image;
			image = null;
			held?.Dispose();
			base.OnFormClosed(e);
		}

		private void ApplyAlwaysOnTop()
		{
			TopMost = alwaysOnTopCheckBox.Checked;
		}

		private void ApplyInitialSize()
		{
			Screen screen = Screen.FromPoint(Cursor.Position);
			int maxWidth = Math.Max(320, screen.WorkingArea.Width - 80);
			int maxHeight = Math.Max(180, screen.WorkingArea.Height - 140);
			double scale = Math.Min(1d, Math.Min((double)maxWidth / image.Width, (double)maxHeight / image.Height));
			int width = Math.Max(320, (int)Math.Round(image.Width * scale));
			int height = Math.Max(180, (int)Math.Round(image.Height * scale) + BarHeight);
			ClientSize = new Size(width, height);
		}

		private void CaptureViewer_KeyDown(object sender, KeyEventArgs e)
		{
			if (e.KeyCode == Keys.Escape)
			{
				e.Handled = true;
				Close();
			}
		}

		private void BeginWindowDrag(object sender, MouseEventArgs e)
		{
			if (e.Button != MouseButtons.Left)
			{
				return;
			}

			ReleaseCapture();
			SendMessage(Handle, WmNcLButtonDown, HtCaption, 0);
		}

		[DllImport("user32.dll")]
		private static extern bool ReleaseCapture();

		[DllImport("user32.dll")]
		private static extern IntPtr SendMessage(IntPtr hWnd, int msg, int wParam, int lParam);

		private sealed class ImageCanvas : Control
		{
			public ImageCanvas()
			{
				SetStyle(
					ControlStyles.AllPaintingInWmPaint |
					ControlStyles.OptimizedDoubleBuffer |
					ControlStyles.ResizeRedraw |
					ControlStyles.UserPaint,
					true);
				BackColor = Color.FromArgb(24, 24, 24);
			}

			public Bitmap Image { get; set; }

			protected override void OnPaint(PaintEventArgs e)
			{
				base.OnPaint(e);
				if (Image == null || Image.Width <= 0 || Image.Height <= 0)
				{
					return;
				}

				e.Graphics.InterpolationMode = InterpolationMode.HighQualityBicubic;
				e.Graphics.PixelOffsetMode = PixelOffsetMode.HighQuality;
				e.Graphics.SmoothingMode = SmoothingMode.HighQuality;
				e.Graphics.DrawImage(Image, GetFittedRectangle(Image.Size, ClientSize));
			}

			private static Rectangle GetFittedRectangle(Size imageSize, Size bounds)
			{
				double scale = Math.Min((double)bounds.Width / imageSize.Width, (double)bounds.Height / imageSize.Height);
				int width = Math.Max(1, (int)Math.Round(imageSize.Width * scale));
				int height = Math.Max(1, (int)Math.Round(imageSize.Height * scale));
				int x = (bounds.Width - width) / 2;
				int y = (bounds.Height - height) / 2;
				return new Rectangle(x, y, width, height);
			}
		}
	}
}
