using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace CloudShot.Overlay
{
	public sealed class InvertedCursorWindow : NativeWindow, IDisposable
	{
		private const int WsPopup = unchecked((int)0x80000000);
		private const int WsExLayered = 0x00080000;
		private const int WsExTransparent = 0x00000020;
		private const int WsExNoActivate = 0x08000000;
		private const int WsExToolWindow = 0x00000080;
		private const int WsExTopmost = 0x00000008;
		private const int WsExNoRedirectionBitmap = 0x00200000;
		private const int UlwAlpha = 0x00000002;
		private const int SwShowNoActivate = 4;
		private const int SwHide = 0;
		private const byte AcSrcOver = 0;
		private const byte AcSrcAlpha = 1;

		private IntPtr memoryDc = IntPtr.Zero;
		private IntPtr dib = IntPtr.Zero;
		private IntPtr dibBits = IntPtr.Zero;
		private IntPtr previousObject = IntPtr.Zero;
		private byte[] transfer;
		private int surfaceWidth;
		private int surfaceHeight;
		private bool shown;
		private bool disposed;

		public InvertedCursorWindow(IntPtr owner)
		{
			CreateParams parameters = new CreateParams();
			parameters.Style = WsPopup;
			parameters.ExStyle = WsExLayered | WsExTransparent | WsExNoActivate | WsExToolWindow | WsExTopmost | WsExNoRedirectionBitmap;
			parameters.Parent = owner;
			parameters.X = 0;
			parameters.Y = 0;
			parameters.Width = 1;
			parameters.Height = 1;
			CreateHandle(parameters);
			memoryDc = CreateCompatibleDC(IntPtr.Zero);
		}

		public void Present(Bitmap bitmap, Point screenPosition, Point hotspot)
		{
			if (disposed || bitmap == null || Handle == IntPtr.Zero)
			{
				return;
			}

			EnsureSurface(bitmap.Width, bitmap.Height);
			CopyBitmap(bitmap);

			POINT destination = new POINT
			{
				x = screenPosition.X - hotspot.X,
				y = screenPosition.Y - hotspot.Y
			};
			SIZE size = new SIZE
			{
				cx = bitmap.Width,
				cy = bitmap.Height
			};
			POINT source = new POINT();
			BLENDFUNCTION blend = new BLENDFUNCTION
			{
				BlendOp = AcSrcOver,
				BlendFlags = 0,
				SourceConstantAlpha = 255,
				AlphaFormat = AcSrcAlpha
			};

			if (!UpdateLayeredWindow(Handle, IntPtr.Zero, ref destination, ref size, memoryDc, ref source, 0, ref blend, UlwAlpha))
			{
				return;
			}

			if (!shown)
			{
				ShowWindow(Handle, SwShowNoActivate);
				shown = true;
			}
		}

		public void HideCursor()
		{
			if (!shown || Handle == IntPtr.Zero)
			{
				return;
			}

			ShowWindow(Handle, SwHide);
			shown = false;
		}

		public void Dispose()
		{
			if (disposed)
			{
				return;
			}

			disposed = true;
			if (memoryDc != IntPtr.Zero && previousObject != IntPtr.Zero)
			{
				SelectObject(memoryDc, previousObject);
				previousObject = IntPtr.Zero;
			}

			if (dib != IntPtr.Zero)
			{
				DeleteObject(dib);
				dib = IntPtr.Zero;
				dibBits = IntPtr.Zero;
			}

			if (memoryDc != IntPtr.Zero)
			{
				DeleteDC(memoryDc);
				memoryDc = IntPtr.Zero;
			}

			if (Handle != IntPtr.Zero)
			{
				DestroyHandle();
			}
		}

		private void EnsureSurface(int width, int height)
		{
			if (dib != IntPtr.Zero && surfaceWidth == width && surfaceHeight == height)
			{
				return;
			}

			if (previousObject != IntPtr.Zero)
			{
				SelectObject(memoryDc, previousObject);
				previousObject = IntPtr.Zero;
			}

			if (dib != IntPtr.Zero)
			{
				DeleteObject(dib);
				dib = IntPtr.Zero;
			}

			BITMAPINFO info = new BITMAPINFO();
			info.biSize = 40;
			info.biWidth = width;
			info.biHeight = -height;
			info.biPlanes = 1;
			info.biBitCount = 32;
			info.biCompression = 0;
			info.biSizeImage = width * height * 4;

			dib = CreateDIBSection(memoryDc, ref info, 0, out dibBits, IntPtr.Zero, 0);
			previousObject = SelectObject(memoryDc, dib);
			surfaceWidth = width;
			surfaceHeight = height;
			int length = width * height * 4;
			if (transfer == null || transfer.Length < length)
			{
				transfer = new byte[length];
			}
		}

		private void CopyBitmap(Bitmap bitmap)
		{
			Rectangle bounds = new Rectangle(0, 0, bitmap.Width, bitmap.Height);
			BitmapData data = bitmap.LockBits(bounds, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
			try
			{
				int rowBytes = bitmap.Width * 4;
				int length = rowBytes * bitmap.Height;
				for (int y = 0; y < bitmap.Height; y++)
				{
					Marshal.Copy(IntPtr.Add(data.Scan0, y * data.Stride), transfer, y * rowBytes, rowBytes);
				}

				Marshal.Copy(transfer, 0, dibBits, length);
			}
			finally
			{
				bitmap.UnlockBits(data);
			}
		}

		[StructLayout(LayoutKind.Sequential)]
		private struct POINT
		{
			public int x;
			public int y;
		}

		[StructLayout(LayoutKind.Sequential)]
		private struct SIZE
		{
			public int cx;
			public int cy;
		}

		[StructLayout(LayoutKind.Sequential)]
		private struct BLENDFUNCTION
		{
			public byte BlendOp;
			public byte BlendFlags;
			public byte SourceConstantAlpha;
			public byte AlphaFormat;
		}

		[StructLayout(LayoutKind.Sequential)]
		private struct BITMAPINFO
		{
			public int biSize;
			public int biWidth;
			public int biHeight;
			public short biPlanes;
			public short biBitCount;
			public int biCompression;
			public int biSizeImage;
			public int biXPelsPerMeter;
			public int biYPelsPerMeter;
			public int biClrUsed;
			public int biClrImportant;
			public int colors;
		}

		[DllImport("user32.dll", SetLastError = true)]
		private static extern bool UpdateLayeredWindow(
			IntPtr hwnd,
			IntPtr hdcDst,
			ref POINT pptDst,
			ref SIZE psize,
			IntPtr hdcSrc,
			ref POINT pptSrc,
			int crKey,
			ref BLENDFUNCTION pblend,
			int dwFlags);

		[DllImport("user32.dll")]
		private static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

		[DllImport("gdi32.dll")]
		private static extern IntPtr CreateCompatibleDC(IntPtr hdc);

		[DllImport("gdi32.dll")]
		private static extern bool DeleteDC(IntPtr hdc);

		[DllImport("gdi32.dll")]
		private static extern IntPtr SelectObject(IntPtr hdc, IntPtr hObject);

		[DllImport("gdi32.dll")]
		private static extern bool DeleteObject(IntPtr hObject);

		[DllImport("gdi32.dll", SetLastError = true)]
		private static extern IntPtr CreateDIBSection(
			IntPtr hdc,
			ref BITMAPINFO pbmi,
			uint usage,
			out IntPtr ppvBits,
			IntPtr hSection,
			uint offset);
	}
}
