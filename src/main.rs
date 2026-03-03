use async_openai::{Client, config::OpenAIConfig};
use clap::Parser;
use serde_json::{Value, json};
use std::{env, process::{self, Command}};

#[derive(Parser)]
#[command(author, version, about)]
struct Args {
    #[arg(short = 'p', long)]
    prompt: String,
}


fn get_tool_capability() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "Read",
                "description": "Read and return the contents of a file",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "file_path": {
                            "type": "string",
                            "description": "The path to the file to read"
                        }
                    },
                    "required": ["file_path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "Write",
                "description": "Write content to a file",
                "parameters": {
                    "type": "object",
                    "required": ["file_path", "content"],
                    "properties": {
                        "file_path": {
                            "type": "string",
                        "   description": "The path of the file to write to"
                        },
                        "content": {
                            "type": "string",
                            "description": "The content to write to the file"
                        }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "Bash",
                "description": "Execute a shell command",
                "parameters": {
                    "type": "object",
                    "required": ["command"],
                    "properties": {
                        "command": {
                            "type": "string",
                            "description": "The command to execute"
                        }
                    }
                }
            }
        })
    ]
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    let base_url = env::var("OPENROUTER_BASE_URL")
        .unwrap_or_else(|_| "https://openrouter.ai/api/v1".to_string());

    let api_key = env::var("OPENROUTER_API_KEY").unwrap_or_else(|_| {
        eprintln!("OPENROUTER_API_KEY is not set");
        process::exit(1);
    });

    let config = OpenAIConfig::new()
        .with_api_base(base_url)
        .with_api_key(api_key);

    let client = Client::with_config(config);


    let mut message=  vec![json!({
        "role": "user",
        "content": args.prompt
    })];

    loop {
        let response: Value = client
            .chat()
            .create_byot(json!({
                "messages": message,
                "tools" : get_tool_capability(),
                "model": "anthropic/claude-haiku-4.5",
            }))
            .await?;
     
        let choice = &response["choices"][0]["message"];
        let tool_calls = &response["choices"][0]["message"]["tool_calls"];
        let first_tool_call = &tool_calls[0];
        let func_name = first_tool_call["function"]["name"].as_str();
     
        message.push(response["choices"][0]["message"].clone());
       
        if tool_calls.is_null() || !tool_calls.is_array() {
            if let Some(content) = choice["content"].as_str() {
                println!("{}", content);
            }
            break;
        }
        if let Some(name) = func_name {
            match name {
                "Read" => {
                    let arg=   first_tool_call["function"]["arguments"].as_str().ok_or("Oops")?;
                    let parsed: serde_json::Value = serde_json::from_str(arg)
                        .map_err(|e| format!("invlaid JSON: {e}"))?;
                    let filename = parsed["file_path"]
                        .as_str()
                        .ok_or("file_path missing")?;
                    let content = tokio::fs::read_to_string(filename).await?;
                    // . Add each tool call result to your messages array.
                    message.push(json!({
                        "role":"tool",
                        "tool_call_id":first_tool_call["id"],
                        "content":content
                    }));
                },
                "Write" => {
                    let arg=   first_tool_call["function"]["arguments"].as_str().ok_or("Oops")?;
                    let parsed: serde_json::Value = serde_json::from_str(arg)
                        .map_err(|e| format!("invlaid JSON: {e}"))?;
                    let filename = parsed["file_path"]
                        .as_str()
                        .ok_or("file_path missing")?;
                    let content = parsed["content"]
                        .as_str()
                        .ok_or("file_path missing")?;
                       
                    tokio::fs::write(filename, content).await?;
                    // . Add each tool call result to your messages array.
                    message.push(json!({
                        "role":"tool",
                        "tool_call_id":first_tool_call["id"],
                        "content":content
                    }));
                },
                "Bash" => {
                    let arg=   first_tool_call["function"]["arguments"].as_str().ok_or("Oops")?;
                    let parsed: Value = serde_json::from_str(arg).map_err(|e| format!("invalid JSON: {e}"))?;
                    let command = parsed["command"].as_str().ok_or("command missing")?;

                    let out = Command::new("sh").args(["-c", command]).output()?;
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let content = format!("{}{}", stdout, stderr);

                    message.push(json!({
                        "role":"tool",
                        "tool_call_id":first_tool_call["id"],
                        "content": content
                    }));
                }
                _ => unimplemented!("Unssupported function"),
            }
        }
    
        
    }
    Ok(())
}