use std::{sync::Arc, time::Duration};

use anyhow::Result;
use clap::Parser;
use image::{DynamicImage, GenericImageView, ImageReader, Rgba};
use rand::seq::SliceRandom;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    sync::RwLock,
    time::{sleep, timeout},
};
#[derive(Parser, Debug)]
#[command(version, about, long_about = None, disable_help_flag = true)]
struct Args {
    #[arg(short, long)]
    server: String,

    #[arg(short, long)]
    image: String,

    #[arg(short, long, default_value = "10")]
    count: u32,

    #[arg(long, default_value = "255")]
    alpha_cutoff: u8,

    #[arg(short, default_value = "0")]
    x: u32,

    #[arg(short, default_value = "0")]
    y: u32,

    #[arg(short, default_value = "0")]
    w: u32,

    #[arg(short, default_value = "0")]
    h: u32,

    #[arg(short, default_value = "1")]
    jobs: u32,
}

#[tokio::main]
async fn main() -> Result<()> {
    println!("♥ pxlflt~");
    let args = Args::parse();

    println!("♥ acquiring screen info...");
    let addr = args.server;
    let mut conn = TcpStream::connect(&addr).await?;
    let (reader, mut writer) = conn.split();
    let mut buf_reader = BufReader::new(reader);

    // get screen size
    let _ = writer.write("SIZE\n".as_bytes()).await?;
    let mut buf = String::new();
    buf_reader.read_line(&mut buf).await?; // reply is ~"SIZE XXXX YYYY"
    let (width_str, height_str) = buf.split_once(" ").unwrap().1.split_once(" ").unwrap();
    let mut width: u32 = width_str.trim().parse().unwrap();
    let mut height: u32 = height_str.trim().parse().unwrap();
    println!("♥ display size: {}×{}", width, height);
    writer.shutdown().await?;

    // zZzZzZ
    sleep(Duration::new(2, 500)).await;

    // apply user image size if set
    if args.w != 0 {
        width = args.w
    };
    if args.h != 0 {
        height = args.h
    };

    // load image
    let image = ImageReader::open(args.image)?
        .with_guessed_format()?
        .decode()?;
    println!(
        "♥ image original size: {}×{}, resizing...",
        image.width(),
        image.height()
    );
    let image = image.resize_to_fill(width, height, image::imageops::FilterType::Triangle);
    let image = Arc::new(image);
    println!("♥ image resized size: {}×{}", image.width(), image.height());
    let chunks =
        create_new_chunks(image.clone(), args.alpha_cutoff, args.jobs as usize).await?;
    let mut pixel_count = 0;
    let image_size: usize = (image.width() * image.height()).try_into()?;
    for chunk in &chunks {
        pixel_count += chunk.len();
    }
    let offset = Arc::new(RwLock::new((args.x, args.y)));
    println!(
        "♥ pixels that will be flood: {} of {} ({}%)",
        pixel_count,
        image_size,
        image_size / pixel_count
    );

    // flood
    println!("♥ flooding the server with hugs, kisses and a whole lot of pixels~");
    let mut jobs = Vec::new();
    for i in 0..args.jobs {
        jobs.push(tokio::spawn(
            flood(
                (chunks[i as usize]).clone(),
                addr.clone(),
                Arc::clone(&offset),
            ),
        ));
    }
    jobs.push(tokio::spawn(offset_apply(offset)));
    for job in jobs {
        match job.await {
            Ok(_) => println!("♥ task exited"),
            Err(e) => eprintln!("† task died: {}", e),
        }
    }
    Ok(())
}

async fn create_new_chunks(
    image: Arc<DynamicImage>,
    alpha_cutoff: u8,
    amount: usize,
) -> Result<Vec<Vec<(u32, u32, Rgba<u8>)>>> {
    let mut pixels: Vec<(u32, u32, Rgba<u8>)> = Vec::new();
    let mut rng = rand::rng();
    for p in image.pixels() {
        if p.2[3] >= alpha_cutoff {
            pixels.push(p);
        }
    }
    pixels.shuffle(&mut rng);
    let mut chunks: Vec<Vec<(u32, u32, Rgba<u8>)>> = Vec::new();
    for chunk in pixels.chunks(pixels.len() / amount) {
        chunks.push(chunk.to_vec());
    }
    Ok(chunks)
}

async fn flood(
    pixels: Vec<(u32, u32, Rgba<u8>)>,
    addr: String,
    offset: Arc<RwLock<(u32, u32)>>,
) -> Result<()> {
    let mut cmd_buf = String::new();
    for (x, y, c) in pixels {
        let _ = std::fmt::write(
            &mut cmd_buf,
            format_args!(
                "PX {} {} {:02x}{:02x}{:02x}\n",
                x, y, c.0[0], c.0[1], c.0[2]
            ),
        );
    }
    let mut cur_offset: (u32, u32) = (0, 0);
    loop {
        println!("♥ flood started.");
        let mut stream = loop {
            let timeout = timeout(Duration::new(5, 0), TcpStream::connect(&addr)).await;
            match timeout {
                Ok(stream) => {
                    match stream {
                        Ok(stream) => break stream,
                        Err(_) => eprintln!("† connection failed, retrying...")
                    }
                },
                Err(_) => eprintln!("† connection timed out, retrying...")
            }
            // if timeout.is_ok() {
            //     let stream = timeout.unwrap();
            //     if stream.is_ok() {
            //         break stream.unwrap();
            //     };
            // } else {
            //     println!("♥ connection timed out")
            // };
        };
        while stream.writable().await.is_ok() {
            if cur_offset != *(offset.read().await) {
                cur_offset = *(offset.read().await);
                let stream_result = stream
                    .write(format!("OFFSET {} {}\n", cur_offset.0, cur_offset.1).as_bytes())
                    .await;
                match stream_result {
                    Ok(bytes) => println!("♥ wrote {} bytes", bytes),
                    Err(e) => eprintln!("† offset application failed: {}", e),
                }
            }
            let _ = stream.write(cmd_buf.as_bytes()).await;
        }
        println!("♥ reconnecting...")
    }
}

async fn offset_apply(offset: Arc<RwLock<(u32, u32)>>) -> Result<()> {
    // setup stdio
    let stdin = tokio::io::stdin();
    let mut stdin = tokio::io::BufReader::new(stdin);
    let mut buf = String::new();

    loop {
        if stdin.read_line(&mut buf).await.is_ok() {
            // parse offset
            let Some((new_x, new_y)) = buf.trim().split_once(" ") else {
                println!("♥ enter offset in format \"x y\" like \"960 540\"");
                continue;
            };

            // change offset
            let mut offset = offset.write().await;
            let new_x_as_u32 = new_x.parse::<u32>();
            if new_x_as_u32.is_err() {
                println!("♥ x coordinate \"{}\" not parsable as u32", new_x);
                continue;
            }

            let new_y_as_u32 = new_y.parse::<u32>();
            if new_y_as_u32.is_err() {
                println!("♥ y coordinate \"{}\" not parsable as u32", new_y);
                continue;
            };
            offset.0 = new_x_as_u32.unwrap();
            offset.1 = new_y_as_u32.unwrap();
            println!("♥ new offset: {}x{}", offset.0, offset.1);
            drop(offset);
        }
        buf.clear();
    }
}
