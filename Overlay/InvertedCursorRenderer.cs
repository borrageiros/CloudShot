using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using CloudShot.Core;

namespace CloudShot.Overlay
{
	public enum OverlayCursorKind
	{
		Cross,
		Arrow,
		IBeam,
		SizeAll,
		SizeNS,
		SizeWE,
		SizeNWSE,
		SizeNESW
	}

	public sealed class InvertedCursorRenderer : IDisposable
	{
		private readonly Dictionary<OverlayCursorKind, CursorMask> masks = new Dictionary<OverlayCursorKind, CursorMask>();
		private Bitmap frame;
		private byte[] frameBuffer;
		private byte[] screenshotScratch;
		private byte[] annotationScratch;
		private bool disposed;

		public Cursor HiddenCursor { get; }

		public InvertedCursorRenderer()
		{
			HiddenCursor = CreateHiddenCursor();
			foreach (OverlayCursorKind kind in Enum.GetValues(typeof(OverlayCursorKind)))
			{
				masks[kind] = CursorMask.FromCursor(kind, ToSystemCursor(kind));
			}
		}

		public Point GetHotspot(OverlayCursorKind kind)
		{
			return GetMask(kind).Hotspot;
		}

		public Bitmap Render(
			OverlayCursorKind kind,
			Point position,
			Bitmap screenshot,
			Bitmap annotationLayer,
			CoordinateMapper mapper)
		{
			if (mapper == null || screenshot == null)
			{
				return null;
			}

			CursorMask mask = GetMask(kind);
			EnsureFrame(mask.Width, mask.Height);
			RenderInvertedFrame(mask, position.X - mask.Hotspot.X, position.Y - mask.Hotspot.Y, screenshot, annotationLayer, mapper);
			return frame;
		}

		public void Dispose()
		{
			if (disposed)
			{
				return;
			}

			disposed = true;
			frame?.Dispose();
			frame = null;
			HiddenCursor?.Dispose();
		}

		private CursorMask GetMask(OverlayCursorKind kind)
		{
			CursorMask mask;
			if (masks.TryGetValue(kind, out mask))
			{
				return mask;
			}

			return masks[OverlayCursorKind.Cross];
		}

		private void EnsureFrame(int width, int height)
		{
			if (frame != null && frame.Width == width && frame.Height == height)
			{
				return;
			}

			frame?.Dispose();
			frame = new Bitmap(width, height, PixelFormat.Format32bppArgb);
		}

		private void RenderInvertedFrame(
			CursorMask mask,
			int destX,
			int destY,
			Bitmap screenshot,
			Bitmap annotationLayer,
			CoordinateMapper mapper)
		{
			int width = mask.Width;
			int height = mask.Height;
			BitmapData frameData = frame.LockBits(
				new Rectangle(0, 0, width, height),
				ImageLockMode.WriteOnly,
				PixelFormat.Format32bppArgb);

			try
			{
				int frameStride = Math.Abs(frameData.Stride);
				frameBuffer = EnsureBuffer(frameBuffer, frameStride * height);

				int imageLeft = destX - mapper.OffsetX;
				int imageTop = destY - mapper.OffsetY;

				CapturedRegion screenshotRegion = CapturedRegion.Copy(screenshot, imageLeft, imageTop, width, height, ref screenshotScratch);
				CapturedRegion annotationRegion = CapturedRegion.Copy(annotationLayer, imageLeft, imageTop, width, height, ref annotationScratch);

				for (int y = 0; y < height; y++)
				{
					int row = y * frameStride;
					for (int x = 0; x < width; x++)
					{
						int pixelIndex = row + x * 4;
						if (!mask.IsSet(x, y))
						{
							frameBuffer[pixelIndex] = 0;
							frameBuffer[pixelIndex + 1] = 0;
							frameBuffer[pixelIndex + 2] = 0;
							frameBuffer[pixelIndex + 3] = 0;
							continue;
						}

						int srcB;
						int srcG;
						int srcR;
						screenshotRegion.Read(x, y, out srcB, out srcG, out srcR);

						int overlayA;
						int overlayB;
						int overlayG;
						int overlayR;
						if (annotationRegion.TryRead(x, y, out overlayB, out overlayG, out overlayR, out overlayA) && overlayA > 0)
						{
							int inverseAlpha = 255 - overlayA;
							srcB = (overlayB * overlayA + srcB * inverseAlpha) / 255;
							srcG = (overlayG * overlayA + srcG * inverseAlpha) / 255;
							srcR = (overlayR * overlayA + srcR * inverseAlpha) / 255;
						}

						frameBuffer[pixelIndex] = (byte)(255 - srcB);
						frameBuffer[pixelIndex + 1] = (byte)(255 - srcG);
						frameBuffer[pixelIndex + 2] = (byte)(255 - srcR);
						frameBuffer[pixelIndex + 3] = 255;
					}
				}

				Marshal.Copy(frameBuffer, 0, frameData.Scan0, frameBuffer.Length);
			}
			finally
			{
				frame.UnlockBits(frameData);
			}
		}

		private static byte[] EnsureBuffer(byte[] buffer, int size)
		{
			if (buffer == null || buffer.Length < size)
			{
				return new byte[size];
			}

			return buffer;
		}

		private static Cursor ToSystemCursor(OverlayCursorKind kind)
		{
			switch (kind)
			{
				case OverlayCursorKind.Arrow:
					return Cursors.Default;
				case OverlayCursorKind.IBeam:
					return Cursors.IBeam;
				case OverlayCursorKind.SizeAll:
					return Cursors.SizeAll;
				case OverlayCursorKind.SizeNS:
					return Cursors.SizeNS;
				case OverlayCursorKind.SizeWE:
					return Cursors.SizeWE;
				case OverlayCursorKind.SizeNWSE:
					return Cursors.SizeNWSE;
				case OverlayCursorKind.SizeNESW:
					return Cursors.SizeNESW;
				default:
					return Cursors.Cross;
			}
		}

		private static Cursor CreateHiddenCursor()
		{
			using (Bitmap bitmap = new Bitmap(32, 32, PixelFormat.Format32bppArgb))
			using (MemoryStream stream = new MemoryStream())
			{
				WriteCursor(stream, bitmap, 0, 0);
				stream.Position = 0;
				return new Cursor(stream);
			}
		}

		private static void WriteCursor(Stream stream, Bitmap bitmap, int hotspotX, int hotspotY)
		{
			int width = bitmap.Width;
			int height = bitmap.Height;
			int maskStride = ((width + 31) / 32) * 4;
			int maskSize = maskStride * height;
			int xorSize = width * height * 4;
			int imageSize = 40 + xorSize + maskSize;

			using (BinaryWriter writer = new BinaryWriter(stream, System.Text.Encoding.UTF8, true))
			{
				writer.Write((short)0);
				writer.Write((short)2);
				writer.Write((short)1);
				writer.Write((byte)width);
				writer.Write((byte)height);
				writer.Write((byte)0);
				writer.Write((byte)0);
				writer.Write((short)hotspotX);
				writer.Write((short)hotspotY);
				writer.Write(imageSize);
				writer.Write(22);
				writer.Write(40);
				writer.Write(width);
				writer.Write(height * 2);
				writer.Write((short)1);
				writer.Write((short)32);
				writer.Write(0);
				writer.Write(xorSize + maskSize);
				writer.Write(0);
				writer.Write(0);
				writer.Write(0);
				writer.Write(0);

				for (int y = height - 1; y >= 0; y--)
				{
					for (int x = 0; x < width; x++)
					{
						Color pixel = bitmap.GetPixel(x, y);
						writer.Write(pixel.B);
						writer.Write(pixel.G);
						writer.Write(pixel.R);
						writer.Write(pixel.A);
					}
				}

				byte[] mask = new byte[maskSize];
				for (int i = 0; i < mask.Length; i++)
				{
					mask[i] = 0xFF;
				}

				writer.Write(mask);
			}
		}

		private sealed class CursorMask
		{
			private readonly bool[] bits;

			private CursorMask(int width, int height, Point hotspot, bool[] bits)
			{
				Width = width;
				Height = height;
				Hotspot = hotspot;
				this.bits = bits;
			}

			public int Width { get; }
			public int Height { get; }
			public Point Hotspot { get; }

			public bool IsSet(int x, int y)
			{
				return bits[y * Width + x];
			}

			public static CursorMask FromCursor(OverlayCursorKind kind, Cursor cursor)
			{
				Size size = cursor.Size;
				if (size.Width <= 0 || size.Height <= 0)
				{
					size = new Size(32, 32);
				}

				Point hotspot = cursor.HotSpot;
				bool[] bits = new bool[size.Width * size.Height];
				int opaqueCount = 0;

				using (Bitmap drawn = new Bitmap(size.Width, size.Height, PixelFormat.Format32bppArgb))
				{
					using (Graphics g = Graphics.FromImage(drawn))
					{
						g.Clear(Color.FromArgb(255, 255, 0, 255));
						cursor.Draw(g, new Rectangle(0, 0, size.Width, size.Height));
					}

					for (int y = 0; y < size.Height; y++)
					{
						for (int x = 0; x < size.Width; x++)
						{
							Color pixel = drawn.GetPixel(x, y);
							bool isMagenta = pixel.R > 250 && pixel.G < 8 && pixel.B > 250;
							bool isSet = !isMagenta && pixel.A > 160;
							bits[y * size.Width + x] = isSet;
							if (isSet)
							{
								opaqueCount++;
							}
						}
					}
				}

				int maxOpaque = size.Width * size.Height * 2 / 5;
				if (opaqueCount == 0 || opaqueCount > maxOpaque)
				{
					Array.Clear(bits, 0, bits.Length);
					ApplyFallbackShape(kind, bits, size.Width, size.Height, hotspot);
				}

				return new CursorMask(size.Width, size.Height, hotspot, bits);
			}

			private static void ApplyFallbackShape(OverlayCursorKind kind, bool[] bits, int width, int height, Point hotspot)
			{
				int cx = Math.Max(0, Math.Min(width - 1, hotspot.X));
				int cy = Math.Max(0, Math.Min(height - 1, hotspot.Y));

				if (kind == OverlayCursorKind.Arrow)
				{
					ApplyFallbackArrow(bits, width, height, cx, cy);
					return;
				}

				if (kind == OverlayCursorKind.IBeam)
				{
					ApplyFallbackIBeam(bits, width, height, cx, cy);
					return;
				}

				ApplyFallbackCross(bits, width, height, cx, cy);
			}

			private static void ApplyFallbackCross(bool[] bits, int width, int height, int cx, int cy)
			{
				int arm = 11;
				int gap = 2;

				for (int x = cx - arm; x <= cx + arm; x++)
				{
					if (x >= 0 && x < width && Math.Abs(x - cx) >= gap)
					{
						bits[cy * width + x] = true;
					}
				}

				for (int y = cy - arm; y <= cy + arm; y++)
				{
					if (y >= 0 && y < height && Math.Abs(y - cy) >= gap)
					{
						bits[y * width + cx] = true;
					}
				}
			}

			private static void ApplyFallbackArrow(bool[] bits, int width, int height, int cx, int cy)
			{
				Point[] points =
				{
					new Point(cx, cy),
					new Point(cx, cy + 16),
					new Point(cx + 4, cy + 12),
					new Point(cx + 7, cy + 19),
					new Point(cx + 9, cy + 18),
					new Point(cx + 6, cy + 11),
					new Point(cx + 12, cy + 11)
				};

				FillPolygonMask(bits, width, height, points);
			}

			private static void ApplyFallbackIBeam(bool[] bits, int width, int height, int cx, int cy)
			{
				for (int y = cy - 8; y <= cy + 8; y++)
				{
					SetMask(bits, width, height, cx, y);
				}

				for (int x = cx - 3; x <= cx + 3; x++)
				{
					SetMask(bits, width, height, x, cy - 8);
					SetMask(bits, width, height, x, cy + 8);
				}
			}

			private static void FillPolygonMask(bool[] bits, int width, int height, Point[] points)
			{
				using (Bitmap bitmap = new Bitmap(width, height, PixelFormat.Format32bppArgb))
				{
					using (Graphics g = Graphics.FromImage(bitmap))
					{
						g.Clear(Color.Transparent);
						g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.None;
						g.FillPolygon(Brushes.White, points);
					}

					for (int y = 0; y < height; y++)
					{
						for (int x = 0; x < width; x++)
						{
							if (bitmap.GetPixel(x, y).A > 128)
							{
								bits[y * width + x] = true;
							}
						}
					}
				}
			}

			private static void SetMask(bool[] bits, int width, int height, int x, int y)
			{
				if (x >= 0 && y >= 0 && x < width && y < height)
				{
					bits[y * width + x] = true;
				}
			}
		}

		private struct CapturedRegion
		{
			private readonly byte[] buffer;
			private readonly int stride;
			private readonly int copiedX;
			private readonly int copiedY;
			private readonly int copiedWidth;
			private readonly int copiedHeight;
			private readonly bool hasData;

			private CapturedRegion(byte[] buffer, int stride, int copiedX, int copiedY, int copiedWidth, int copiedHeight)
			{
				this.buffer = buffer;
				this.stride = stride;
				this.copiedX = copiedX;
				this.copiedY = copiedY;
				this.copiedWidth = copiedWidth;
				this.copiedHeight = copiedHeight;
				hasData = buffer != null;
			}

			public static CapturedRegion Copy(Bitmap bitmap, int sourceX, int sourceY, int width, int height, ref byte[] scratch)
			{
				if (bitmap == null)
				{
					return new CapturedRegion(null, 0, 0, 0, 0, 0);
				}

				int left = Math.Max(0, sourceX);
				int top = Math.Max(0, sourceY);
				int right = Math.Min(bitmap.Width, sourceX + width);
				int bottom = Math.Min(bitmap.Height, sourceY + height);
				if (left >= right || top >= bottom)
				{
					return new CapturedRegion(null, 0, 0, 0, 0, 0);
				}

				int copiedWidth = right - left;
				int copiedHeight = bottom - top;
				Rectangle rect = new Rectangle(left, top, copiedWidth, copiedHeight);
				BitmapData data = bitmap.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);

				try
				{
					int rowBytes = copiedWidth * 4;
					int length = rowBytes * copiedHeight;
					if (scratch == null || scratch.Length < length)
					{
						scratch = new byte[length];
					}

					for (int y = 0; y < copiedHeight; y++)
					{
						Marshal.Copy(IntPtr.Add(data.Scan0, y * data.Stride), scratch, y * rowBytes, rowBytes);
					}

					return new CapturedRegion(scratch, rowBytes, left - sourceX, top - sourceY, copiedWidth, copiedHeight);
				}
				finally
				{
					bitmap.UnlockBits(data);
				}
			}

			public void Read(int x, int y, out int b, out int g, out int r)
			{
				int a;
				if (!TryRead(x, y, out b, out g, out r, out a))
				{
					b = 0;
					g = 0;
					r = 0;
				}
			}

			public bool TryRead(int x, int y, out int b, out int g, out int r, out int a)
			{
				int localX = x - copiedX;
				int localY = y - copiedY;
				if (!hasData || localX < 0 || localY < 0 || localX >= copiedWidth || localY >= copiedHeight)
				{
					b = 0;
					g = 0;
					r = 0;
					a = 0;
					return false;
				}

				int index = localY * stride + localX * 4;
				b = buffer[index];
				g = buffer[index + 1];
				r = buffer[index + 2];
				a = buffer[index + 3];
				return true;
			}
		}
	}
}
